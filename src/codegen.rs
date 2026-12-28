// codegen.rs — x86-64 machine-code generation for numeric expressions.
//
// Expressions that are purely numeric/boolean (integer and float literals,
// column references, arithmetic, comparisons, AND/OR/NOT, and a small set
// of math functions) are compiled from the parsed expression
// to native x86-64 code, allocated with mmap and executed directly. Anything
// else uses the typed scalar JIT. The generated function takes a
// pointer to an f64 frame (one slot per distinct column, in first-use order)
// and returns an f64 in xmm0; booleans are 1.0/0.0. Division by zero and
// other non-finite results are detected by the caller and re-evaluated by the
// typed JIT, which applies Oracle's NULL-propagation rules.

pub(crate) mod packed;
use crate::jit_cache::{Cache, Code};
use std::sync::{Arc, LazyLock, Mutex};

use crate::sql::ast::{Expr, Value};
use crate::sql::RowCtx;

type NumericFn = unsafe extern "C" fn(*const f64) -> f64;

extern "C" {
    fn fmod(x: f64, y: f64) -> f64;
    fn pow(x: f64, y: f64) -> f64;
    fn floor(x: f64) -> f64;
    fn ceil(x: f64) -> f64;
    fn round(x: f64) -> f64;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NumType { Int, Float, Bool }

/// True when the subtree contains a Float literal with a fractional
/// part (a decimal literal such as `0.06`). Such arithmetic goes
/// through exact decimal evaluation instead of f64 codegen.
fn has_fractional_literal(expr: &Expr) -> bool {
    match expr {
        Expr::Lit(Value::Float(f)) => f.fract() != 0.0,
        Expr::Bin { left, right, .. } => has_fractional_literal(left) || has_fractional_literal(right),
        Expr::Un { inner, .. } => has_fractional_literal(inner),
        Expr::Call { args, .. } => args.iter().any(has_fractional_literal),
        _ => false,
    }
}

/// Static numeric type of an expression, or None when the expression is not
/// codegen-able. Column references have unknown type: they are allowed in
/// arithmetic (resolved at run time) but division with two unknown/Int
/// operands is rejected so integer division keeps integer semantics.
pub(crate) fn codegen_type(expr: &Expr) -> Option<NumType> {
    match expr {
        Expr::Lit(Value::Int(_)) => Some(NumType::Int),
        Expr::Lit(Value::Float(_)) => Some(NumType::Float),
        Expr::Lit(Value::Bool(_)) => Some(NumType::Bool),
        Expr::Lit(_) => None,
        Expr::Col(_) => Some(NumType::Float), // unknown; resolved from the row at run time
        Expr::Bin { op, left, right } => {
            // Decimal-literal arithmetic (e.g. .06 + 0.01) must use
            // exact decimal semantics in eval_bin, not raw f64.
            if matches!(op.as_str(), "+" | "-" | "*" | "/")
                && (has_fractional_literal(left) || has_fractional_literal(right)) {
                return None;
            }
            let (l, r) = (codegen_type(left)?, codegen_type(right)?);
            match op.as_str() {
                "+" | "-" | "*" => Some(if l == NumType::Float || r == NumType::Float { NumType::Float } else { NumType::Int }),
                "/" => {
                    if l == NumType::Float || r == NumType::Float { Some(NumType::Float) } else { None }
                }
                "%" => Some(if l == NumType::Float || r == NumType::Float { NumType::Float } else { NumType::Int }),
                "**" => Some(NumType::Float),
                "=" | "<>" | "<" | ">" | "<=" | ">=" | "and" | "or" => Some(NumType::Bool),
                _ => None,
            }
        }
        Expr::Un { op, inner } => match op.as_str() {
            "-" => codegen_type(inner),
            "not" => { codegen_type(inner)?; Some(NumType::Bool) }
            _ => None,
        },
        Expr::Call { name, args, .. } => match name.as_str() {
            "ABS" => { if args.len() == 1 { codegen_type(&args[0]) } else { None } }
            "FLOOR" | "CEIL" | "ROUND" => {
                if args.len() == 1 { codegen_type(&args[0])?; Some(NumType::Int) } else { None }
            }
            "SQRT" => { if args.len() == 1 { codegen_type(&args[0])?; Some(NumType::Float) } else { None } }
            "POWER" => { if args.len() == 2 { codegen_type(&args[0])?; codegen_type(&args[1])?; Some(NumType::Float) } else { None } }
            "MOD" => {
                if args.len() == 2 {
                    let (l, r) = (codegen_type(&args[0])?, codegen_type(&args[1])?);
                    Some(if l == NumType::Float || r == NumType::Float { NumType::Float } else { NumType::Int })
                } else { None }
            }
            _ => None,
        },
        _ => None,
    }
}

/// Collect distinct column names in first-use order (the JIT frame layout).
/// Keep the numeric shape eligible for a direct plan, but require
/// typed native code if one of its constants would lose precision.
fn collect_vars(expr: &Expr, vars: &mut Vec<String>) -> Option<()> {
    match expr {
        Expr::Lit(value) if value.is_wide_integer() => return None,
        Expr::Col(name) => {
            if !vars.iter().any(|v| v.eq_ignore_ascii_case(name)) {
                vars.push(name.clone());
            }
        }
        Expr::Bin { left, right, .. } => {
            collect_vars(left, vars)?;
            collect_vars(right, vars)?;
        }
        Expr::Un { inner, .. } => collect_vars(inner, vars)?,
        Expr::Call { args, .. } => {
            for arg in args {
                collect_vars(arg, vars)?;
            }
        }
        _ => {}
    }
    Some(())
}

/// x86-64 emitter: stack-based evaluation. Each subexpression leaves its
/// result in xmm0; operands are pushed/popped on the machine stack.
struct Emitter {
    // Values are private to one prepared evaluation. Code reads them after
    // the column slots and can be reused for other bind values.
    constants: Vec<f64>,
    bytes: Vec<u8>,
    /// Number of pushed operand values (for 16-byte stack alignment at calls).
    depth: usize,
}

impl Emitter {
    fn emit(&mut self, byte: u8) { self.bytes.push(byte); }
    fn emit_all(&mut self, bytes: &[u8]) { self.bytes.extend_from_slice(bytes); }
    fn emit_u32(&mut self, value: u32) { self.bytes.extend_from_slice(&value.to_le_bytes()); }
    fn emit_u64(&mut self, value: u64) { self.bytes.extend_from_slice(&value.to_le_bytes()); }

    fn parameter(&mut self, columns: usize, value: f64) {
        let index = columns + self.constants.len();
        self.constants.push(value);
        self.load_var(index);
    }

    fn load_var(&mut self, index: usize) {
        self.emit_all(&[0xF2, 0x0F, 0x10, 0x87]); // movsd xmm0, [rdi + disp32]
        self.emit_u32((index * 8) as u32);
    }

    fn push(&mut self) {
        self.emit_all(&[0x48, 0x83, 0xEC, 0x08]); // sub rsp, 8
        self.emit_all(&[0xF2, 0x0F, 0x11, 0x04, 0x24]); // movsd [rsp], xmm0
        self.depth += 1;
    }

    /// Pop the top operand into xmm0 (xmm1 currently holds the other operand).
    fn pop_into_xmm0(&mut self) {
        self.emit_all(&[0xF2, 0x0F, 0x10, 0x04, 0x24]); // movsd xmm0, [rsp]
        self.emit_all(&[0x48, 0x83, 0xC4, 0x08]); // add rsp, 8
        self.depth -= 1;
    }

    /// Convert xmm0 to 0.0/1.0 (nonzero test against 0.0).
    fn normalize(&mut self, reg: u8) {
        // pxor xmm2, xmm2 (zero)
        self.emit_all(&[0x66, 0x0F, 0xEF, 0xD2]);
        // comisd xmm{reg}, xmm2
        self.emit_all(&[0x66, 0x0F, 0x2F, 0xD0 | (reg & 7)]);
        // setne al; movzx eax, al; cvtsi2sd xmm{reg}, rax
        self.emit_all(&[0x0F, 0x95, 0xC0, 0x0F, 0xB6, 0xC0, 0xF2, 0x48, 0x0F, 0x2A, 0xC0 | ((reg & 7) << 3)]);
    }

    fn call_libm(&mut self, address: usize) {
        // rdi is caller-saved. Later instructions can still read the input
        // frame after this call. The push also aligns an even-depth stack.
        self.emit(0x57); // push rdi
        let pad = self.depth % 2 != 0;
        if pad { self.emit_all(&[0x48, 0x83, 0xEC, 0x08]); }
        self.emit_all(&[0x48, 0xB8]);
        self.emit_u64(address as u64);
        self.emit_all(&[0xFF, 0xD0]); // call rax
        if pad { self.emit_all(&[0x48, 0x83, 0xC4, 0x08]); }
        self.emit(0x5f); // pop rdi
    }

    fn emit_expr(&mut self, expr: &Expr, vars: &[String]) {
        match expr {
            Expr::Lit(Value::Int(n)) => self.parameter(vars.len(), *n as f64),
            Expr::Lit(Value::Float(f)) => self.parameter(vars.len(), *f),
            Expr::Lit(Value::Bool(b)) => self.parameter(vars.len(), if *b { 1.0 } else { 0.0 }),
            Expr::Col(name) => {
                let index = vars.iter().position(|v| v.eq_ignore_ascii_case(name)).unwrap_or(0);
                self.load_var(index);
            }
            Expr::Un { op, inner } => match op.as_str() {
                "-" => {
                    self.emit_expr(inner, vars);
                    self.emit_all(&[0x48, 0xB8]);
                    self.emit_u64(0x8000_0000_0000_0000);
                    self.emit_all(&[0x66, 0x48, 0x0F, 0x6E, 0xC8]); // movq xmm1, rax
                    self.emit_all(&[0x66, 0x0F, 0x57, 0xC1]); // xorpd xmm0, xmm1
                }
                "not" => {
                    self.emit_expr(inner, vars);
                    self.normalize(0);
                    self.emit_all(&[0x48, 0xB8]);
                    self.emit_u64(1.0f64.to_bits());
                    self.emit_all(&[0x66, 0x48, 0x0F, 0x6E, 0xC8]); // movq xmm1, rax
                    self.emit_all(&[0xF2, 0x0F, 0x5C, 0xC8]); // subsd xmm1, xmm0
                    self.emit_all(&[0xF2, 0x0F, 0x10, 0xC1]); // movsd xmm0, xmm1
                }
                _ => {}
            },
            Expr::Bin { op, left, right } => {
                self.emit_expr(left, vars);
                self.push();
                self.emit_expr(right, vars);
                // xmm0 = right; move it to xmm1, pop left into xmm0.
                self.emit_all(&[0xF2, 0x0F, 0x10, 0xC8]); // movsd xmm1, xmm0
                self.pop_into_xmm0();
                match op.as_str() {
                    "+" => self.emit_all(&[0xF2, 0x0F, 0x58, 0xC1]), // addsd xmm0, xmm1
                    "-" => self.emit_all(&[0xF2, 0x0F, 0x5C, 0xC1]), // subsd
                    "*" => self.emit_all(&[0xF2, 0x0F, 0x59, 0xC1]), // mulsd
                    "/" => self.emit_all(&[0xF2, 0x0F, 0x5E, 0xC1]), // divsd
                    "%" => self.call_libm(fmod as *const () as usize),
                    "**" => self.call_libm(pow as *const () as usize),
                    "=" | "<>" | "<" | ">" | "<=" | ">=" => {
                        // comisd xmm0, xmm1; setcc al; movzx; cvtsi2sd
                        self.emit_all(&[0x66, 0x0F, 0x2F, 0xC1]);
                        let cc: u8 = match op.as_str() {
                            "=" => 0x94, "<>" => 0x95, "<" => 0x92, "<=" => 0x96, ">" => 0x97, _ => 0x93,
                        };
                        self.emit_all(&[0x0F, cc, 0xC0, 0x0F, 0xB6, 0xC0, 0xF2, 0x48, 0x0F, 0x2A, 0xC0]);
                    }
                    "and" => {
                        self.normalize(0);
                        self.normalize(1);
                        self.emit_all(&[0xF2, 0x0F, 0x59, 0xC1]); // mulsd xmm0, xmm1
                    }
                    "or" => {
                        self.normalize(0);
                        self.normalize(1);
                        self.emit_all(&[0x66, 0x0F, 0xE8, 0xC1]); // maxsd xmm0, xmm1
                    }
                    _ => {}
                }
            }
            Expr::Call { name, args, .. } => match name.as_str() {
                "ABS" => {
                    self.emit_expr(&args[0], vars);
                    self.emit_all(&[0x48, 0xB8]);
                    self.emit_u64(0x7FFF_FFFF_FFFF_FFFF);
                    self.emit_all(&[0x66, 0x48, 0x0F, 0x6E, 0xC8]); // movq xmm1, rax
                    self.emit_all(&[0x66, 0x0F, 0x54, 0xC8]); // andpd xmm0, xmm1
                }
                "SQRT" => {
                    self.emit_expr(&args[0], vars);
                    self.emit_all(&[0xF2, 0x0F, 0x51, 0xC0]); // sqrtsd xmm0, xmm0
                }
                "FLOOR" | "CEIL" | "ROUND" => {
                    self.emit_expr(&args[0], vars);
                    let address = match name.as_str() { "FLOOR" => floor as *const () as usize, "CEIL" => ceil as *const () as usize, _ => round as *const () as usize };
                    self.call_libm(address);
                }
                "POWER" => {
                    self.emit_expr(&args[0], vars);
                    self.push();
                    self.emit_expr(&args[1], vars);
                    self.emit_all(&[0xF2, 0x0F, 0x10, 0xC8]); // movsd xmm1, xmm0
                    self.pop_into_xmm0();
                    self.call_libm(pow as *const () as usize);
                }
                "MOD" => {
                    self.emit_expr(&args[0], vars);
                    self.push();
                    self.emit_expr(&args[1], vars);
                    self.emit_all(&[0xF2, 0x0F, 0x10, 0xC8]);
                    self.pop_into_xmm0();
                    self.call_libm(fmod as *const () as usize);
                }
                _ => {}
            },
            _ => {}
        }
    }
}

static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Cache::shared);

fn lookup_compiled(expr: &Expr) -> Option<(Arc<Code>, Vec<f64>)> {
    let mut vars = Vec::new();
    collect_vars(expr, &mut vars)?;
    let mut emitter = Emitter { bytes: Vec::new(), constants: Vec::new(), depth: 0 };
    emitter.emit_expr(expr, &vars);
    emitter.emit(0xC3); // ret
    // Exact bytes determine all loads and operations. Include the variable
    // layout because it is retained by Code and used by subsequent binders.
    let key = bincode::serialize(&(&vars, &emitter.bytes)).ok()?;
    let code = CACHE.lock().ok()?.get_or_compile(key, || (emitter.bytes, vars))?;
    let mut frame = Vec::with_capacity(code.variables.len() + emitter.constants.len());
    frame.resize(code.variables.len(), 0.0);
    frame.extend(emitter.constants);
    Some((code, frame))
}

/// Try to evaluate a numeric/boolean expression with generated machine code.
/// Returns None when the expression is not codegen-able, a variable cannot be
/// resolved to a number, or the result is non-finite (e.g. division by
/// zero) — the caller then uses the typed JIT.
pub fn eval_jit(expr: &Expr, row: &RowCtx) -> Option<Value> {
    Prepared::new(expr)?.run(row)
}

// The schema belongs to a binding, not the global machine-code cache.
// Resolve the kind once, but read the current position on every row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NumericInput {
    Column(usize),
    RowNumber,
    Missing,
}

impl NumericInput {
    fn bind(name: &str, schema: &RowCtx) -> Self {
        if name.eq_ignore_ascii_case("ROWNUM") {
            Self::RowNumber
        } else {
            schema.slot(name).map_or(Self::Missing, Self::Column)
        }
    }

    #[inline]
    fn read(self, row: &RowCtx) -> Option<f64> {
        let value = match self {
            Self::Column(slot) => row.vals.get(slot)?,
            Self::RowNumber => return (row.rownum > 0).then_some(row.rownum as f64),
            Self::Missing => return None,
        };
        match value {
            Value::Int(n) if !value.is_wide_integer() => Some(*n as f64),
            Value::Float(f) => Some(*f),
            Value::Bool(b) => Some(u8::from(*b) as f64),
            _ => None,
        }
    }
}

/// Native expression with reusable per-scan scratch space. The entry point
/// and variable order come from the same compiled cache record.
pub(crate) struct Prepared {
    compiled: Arc<Code>,
    result_type: NumType,
    frame: Vec<f64>,
    slots: Vec<NumericInput>,
}

impl Prepared {
    pub(crate) fn new(expr: &Expr) -> Option<Self> {
        let result_type = codegen_type(expr)?;
        let (compiled, frame) = lookup_compiled(expr)?;
        Some(Self { compiled, result_type, frame, slots: Vec::new() })
    }

    pub(crate) fn bind(&mut self, row: &RowCtx) {
        self.slots = self.compiled.variables.iter()
            .map(|name| NumericInput::bind(name, row))
            .collect();
    }

    pub(crate) fn frame_len(&self) -> usize {
        self.frame.len()
    }

    /// Fill the constant suffix once. Each invocation writes the variable
    /// prefix before entering native code. Literal types are part of the key.
    pub(crate) fn bind_constants(&self, arguments: &[Value], frame: &mut [f64]) {
        let constants = &mut frame[self.compiled.variables.len()..self.frame_len()];
        assert_eq!(constants.len(), arguments.len());
        for (slot, value) in constants.iter_mut().zip(arguments) {
            debug_assert!(!value.is_wide_integer());
            *slot = match value {
                Value::Int(n) => *n as f64,
                Value::Float(f) => *f,
                Value::Bool(b) => u8::from(*b) as f64,
                _ => unreachable!("non-numeric argument in numeric template"),
            };
        }
    }

    pub(crate) fn run(&mut self, row: &RowCtx) -> Option<Value> {
        Self::evaluate(&self.compiled, self.result_type, &self.slots, &mut self.frame, row)
    }

    /// The shared template supplies the code and slots, the site owns its
    /// writable frame. Check its extent before passing any pointer to the JIT.
    pub(crate) fn run_bound(&self, row: &RowCtx, frame: &mut [f64]) -> Option<Value> {
        let frame = &mut frame[..self.frame_len()];
        Self::evaluate(&self.compiled, self.result_type, &self.slots, frame, row)
    }

    // The numeric ABI is called for every candidate. Keep the frame and
    // bound slots in the caller to avoid spilling arguments onto the stack.
    #[inline(always)]
    fn evaluate(
        compiled: &Code,
        result_type: NumType,
        slots: &[NumericInput],
        frame: &mut [f64],
        row: &RowCtx,
    ) -> Option<Value> {
        // One-shot eval_jit has no schema binding. Resolve those inputs
        // lazily without allocating a slot array for a single evaluation.
        let variables = &mut frame[..compiled.variables.len()];
        if slots.len() == variables.len() {
            for (dest, input) in variables.iter_mut().zip(slots) {
                *dest = input.read(row)?;
            }
        } else {
            for (dest, name) in variables.iter_mut().zip(&compiled.variables) {
                *dest = NumericInput::bind(name, row).read(row)?;
            }
        }
        // SAFETY: this cache contains only NumericFn code. The Arc owns the
        // mapping through the call, and the entire input frame is populated.
        let result = unsafe {
            let func: NumericFn = std::mem::transmute(compiled.entry());
            func(frame.as_ptr())
        };
        if !result.is_finite() { return None; }
        Some(match result_type {
            NumType::Bool => Value::Bool(result != 0.0),
            NumType::Int => {
                if result.fract() == 0.0 && result.abs() < 9_007_199_254_740_992.0 {
                    Value::Int(result as i64)
                } else {
                    return None;
                }
            }
            NumType::Float => Value::Float(result),
        })
    }
}

#[cfg(test)]
mod cache_tests {
    use super::*;

    #[test]
    fn numeric_binding_distinguishes_row_numbers_from_missing_names() {
        let expression = Expr::Bin {
            op: "+".into(),
            left: Box::new(Expr::Col("rOwNuM".into())),
            right: Box::new(Expr::Col("QTY".into())),
        };
        let mut site = Prepared::new(&expression).unwrap();
        let mut missing = RowCtx::new(&[], &[], &[]);
        missing.rownum = 4;
        site.bind(&missing);
        assert!(site.run(&missing).is_none());
        assert_ne!(site.slots[0], site.slots[1], "ROWNUM still requires its name");

        let cols = [crate::sql::ast::Column {
            name: "qty".into(),
            ..Default::default()
        }];
        let cells = [Value::Int(7)];
        let mut row = RowCtx::new(&cols, &cells, &[]);
        let mut unbound = Prepared::new(&expression).unwrap();
        assert!(Arc::ptr_eq(&site.compiled, &unbound.compiled));
        site.bind(&row);
        let mut frame = vec![0.0; site.frame_len()];
        assert!(site.run_bound(&row, &mut frame).is_none());
        for number in [1, 4, 9] {
            row.rownum = number;
            let expected = (number + 7) as f64;
            for result in [
                site.run(&row),
                site.run_bound(&row, &mut frame),
                unbound.run(&row),
            ] {
                assert!(matches!(result, Some(Value::Float(v)) if v == expected));
            }
        }
        for value in [Value::Null, Value::Text("7".into()), Value::Int(1 << 53)] {
            let row = RowCtx { vals: std::slice::from_ref(&value), ..row };
            assert!(site.run_bound(&row, &mut frame).is_none());
        }
    }

    #[test]
    fn different_literal_bindings_share_a_kernel_and_keep_private_values() {
        let expression = |n| Expr::Bin {
            op: "+".into(),
            left: Box::new(Expr::Call {
                name: "POWER".into(), distinct: false,
                args: vec![Expr::Lit(Value::Int(2)), Expr::Lit(Value::Int(3))],
            }),
            right: Box::new(Expr::Lit(Value::Int(n))),
        };
        let mut a = Prepared::new(&expression(4)).unwrap();
        let mut b = Prepared::new(&expression(9)).unwrap();
        let row = RowCtx::new(&[], &[], &[]);
        assert!(matches!(a.run(&row), Some(Value::Float(12.0))));
        assert!(matches!(b.run(&row), Some(Value::Float(17.0))));
        assert!(matches!(a.run(&row), Some(Value::Float(12.0))));
        assert!(Arc::ptr_eq(&a.compiled, &b.compiled));
    }

    #[test]
    fn precision_round_uses_the_typed_kernel() {
        let expr = Expr::Call {
            name: "ROUND".into(), distinct: false,
            args: vec![Expr::Lit(Value::Float(2.347)), Expr::Lit(Value::Int(2))],
        };
        let result = crate::sql::eval(&expr, &RowCtx::new(&[], &[], &[]));
        assert!(matches!(result,Value::Float(v) if (v-2.35).abs()<1e-12),"{result:?}");
    }

    #[test]
    fn prepared_expression_survives_cache_eviction() {
        let expr = Expr::Lit(Value::Int(123));
        let mut prepared = Prepared::new(&expr).unwrap();
        let key = format!("{expr:?}");
        let held = Arc::downgrade(&prepared.compiled);
        // Publish more than one cache budget through the actual emitter.
        for n in 0..=2048 {
            // Vary the layout since literal changes now share code.
            let _ = Prepared::new(&Expr::Col(format!("column_{n}"))).unwrap();
        }
        assert!(matches!(prepared.run(&RowCtx::new(&[], &[], &[])), Some(Value::Int(123))));
        drop(prepared);
        assert!(held.upgrade().is_none(), "evicted code still retained for {key}");
    }
}
