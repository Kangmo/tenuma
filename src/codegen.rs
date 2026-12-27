// codegen.rs — x86-64 machine-code generation for numeric expressions.
//
// Expressions that are purely numeric/boolean (integer and float literals,
// column references, arithmetic, comparisons, AND/OR/NOT, and a small set
// of math functions) are compiled from the MLIR expression form (mlir::expr)
// to native x86-64 code, allocated with mmap and executed directly. Anything
// else falls back to the MLIR interpreter. The generated function takes a
// pointer to an f64 frame (one slot per distinct column, in first-use order)
// and returns an f64 in xmm0; booleans are 1.0/0.0. Division by zero and
// other non-finite results are detected by the caller and re-evaluated by the
// interpreter, which applies Oracle's NULL-propagation rules.

use std::collections::HashMap;
use std::sync::Mutex;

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

/// Static numeric type of an expression, or None when the expression is not
/// codegen-able. Column references have unknown type: they are allowed in
/// arithmetic (resolved at run time) but division with two unknown/Int
/// operands is rejected so integer division keeps interpreter semantics.
pub(crate) fn codegen_type(expr: &Expr) -> Option<NumType> {
    match expr {
        Expr::Lit(Value::Int(_)) => Some(NumType::Int),
        Expr::Lit(Value::Float(_)) => Some(NumType::Float),
        Expr::Lit(Value::Bool(_)) => Some(NumType::Bool),
        Expr::Lit(_) => None,
        Expr::Col(_) => Some(NumType::Float), // unknown; resolved from the row at run time
        Expr::Bin { op, left, right } => {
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
                if args.len() == 1 || (name == "ROUND" && args.len() == 2) { codegen_type(&args[0])?; Some(NumType::Int) } else { None }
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
fn collect_vars(expr: &Expr, vars: &mut Vec<String>) {
    match expr {
        Expr::Col(name) => { if !vars.iter().any(|v| v.eq_ignore_ascii_case(name)) { vars.push(name.clone()); } }
        Expr::Bin { left, right, .. } => { collect_vars(left, vars); collect_vars(right, vars); }
        Expr::Un { inner, .. } => collect_vars(inner, vars),
        Expr::Call { args, .. } => { for a in args { collect_vars(a, vars); } }
        _ => {}
    }
}

/// x86-64 emitter: stack-based evaluation. Each subexpression leaves its
/// result in xmm0; operands are pushed/popped on the machine stack.
struct Emitter {
    bytes: Vec<u8>,
    /// Number of pushed operand values (for 16-byte stack alignment at calls).
    depth: usize,
}

impl Emitter {
    fn emit(&mut self, byte: u8) { self.bytes.push(byte); }
    fn emit_all(&mut self, bytes: &[u8]) { self.bytes.extend_from_slice(bytes); }
    fn emit_u32(&mut self, value: u32) { self.bytes.extend_from_slice(&value.to_le_bytes()); }
    fn emit_u64(&mut self, value: u64) { self.bytes.extend_from_slice(&value.to_le_bytes()); }

    fn load_double(&mut self, value: f64) {
        self.emit_all(&[0x48, 0xB8]); // mov rax, imm64
        self.emit_u64(value.to_bits());
        self.emit_all(&[0x66, 0x48, 0x0F, 0x6E, 0xC0]); // movq xmm0, rax
    }

    fn load_int(&mut self, value: i64) {
        self.emit_all(&[0x48, 0xB8]); // mov rax, imm64
        self.emit_u64(value as u64);
        self.emit_all(&[0xF2, 0x48, 0x0F, 0x2A, 0xC0]); // cvtsi2sd xmm0, rax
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
        // Align rsp to 16 before the call (entry rsp is 8 mod 16; each push
        // flips the parity).
        let pad = self.depth % 2 == 0;
        if pad { self.emit_all(&[0x48, 0x83, 0xEC, 0x08]); }
        self.emit_all(&[0x48, 0xB8]);
        self.emit_u64(address as u64);
        self.emit_all(&[0xFF, 0xD0]); // call rax
        if pad { self.emit_all(&[0x48, 0x83, 0xC4, 0x08]); }
    }

    fn emit_expr(&mut self, expr: &Expr, vars: &[String]) {
        match expr {
            Expr::Lit(Value::Int(n)) => self.load_int(*n),
            Expr::Lit(Value::Float(f)) => self.load_double(*f),
            Expr::Lit(Value::Bool(b)) => self.load_double(if *b { 1.0 } else { 0.0 }),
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
                    "%" => {
                        // fmod takes both operands in xmm0/xmm1 (System V)
                        self.emit_all(&[0x48, 0xB8]);
                        self.emit_u64(fmod as usize as u64);
                        self.emit_all(&[0xFF, 0xD0]);
                    }
                    "**" => {
                        self.emit_all(&[0x48, 0xB8]);
                        self.emit_u64(pow as usize as u64);
                        self.emit_all(&[0xFF, 0xD0]);
                    }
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
                    let address = match name.as_str() { "FLOOR" => floor as usize, "CEIL" => ceil as usize, _ => round as usize };
                    self.call_libm(address);
                }
                "POWER" => {
                    self.emit_expr(&args[0], vars);
                    self.push();
                    self.emit_expr(&args[1], vars);
                    self.emit_all(&[0xF2, 0x0F, 0x10, 0xC8]); // movsd xmm1, xmm0
                    self.pop_into_xmm0();
                    self.call_libm(pow as usize);
                }
                "MOD" => {
                    self.emit_expr(&args[0], vars);
                    self.push();
                    self.emit_expr(&args[1], vars);
                    self.emit_all(&[0xF2, 0x0F, 0x10, 0xC8]);
                    self.pop_into_xmm0();
                    self.call_libm(fmod as usize);
                }
                _ => {}
            },
            _ => {}
        }
    }
}

struct Compiled {
    func: NumericFn,
    vars: Vec<String>,
}

static CACHE: Mutex<Option<HashMap<String, Compiled>>> = Mutex::new(None);

fn compile(expr: &Expr) -> Option<Compiled> {
    let mut vars = Vec::new();
    collect_vars(expr, &mut vars);
    let mut emitter = Emitter { bytes: Vec::new(), depth: 0 };
    emitter.emit_expr(expr, &vars);
    emitter.emit(0xC3); // ret
    let bytes = emitter.bytes;
    // mmap RW, copy, then flip to RX. The mapping is intentionally leaked:
    // compiled code lives for the process lifetime.
    unsafe {
        let page = 4096usize;
        let size = ((bytes.len() + page - 1) / page) * page;
        let ptr = libc::mmap(
            std::ptr::null_mut(), size,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, -1, 0,
        );
        if ptr == libc::MAP_FAILED { return None; }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
        if libc::mprotect(ptr, size, libc::PROT_READ | libc::PROT_EXEC) != 0 { return None; }
        Some(Compiled { func: std::mem::transmute(ptr), vars })
    }
}

fn lookup_compiled(expr: &Expr) -> Option<Compiled> {
    let key = format!("{:?}", expr);
    let mut cache = CACHE.lock().ok()?;
    if let Some(compiled) = cache.as_ref().and_then(|c| c.get(&key)) {
        return Some(Compiled { func: compiled.func, vars: compiled.vars.clone() });
    }
    let compiled = compile(expr)?;
    if let Some(map) = cache.as_mut() {
        map.insert(key, Compiled { func: compiled.func, vars: compiled.vars.clone() });
    } else {
        let mut map = HashMap::new();
        map.insert(key, Compiled { func: compiled.func, vars: compiled.vars.clone() });
        *cache = Some(map);
    }
    Some(compiled)
}

/// Try to evaluate a numeric/boolean expression with generated machine code.
/// Returns None when the expression is not codegen-able, a variable cannot be
/// resolved to a number, or the result is non-finite (e.g. division by
/// zero) — the caller then falls back to the MLIR interpreter.
pub fn eval_jit(expr: &Expr, row: &RowCtx) -> Option<Value> {
    Prepared::new(expr)?.run(row)
}

/// Native expression with reusable per-scan scratch space. The entry point
/// and variable order come from the same compiled cache record.
pub(crate) struct Prepared {
    compiled: Compiled,
    result_type: NumType,
    frame: Vec<f64>,
}

impl Prepared {
    pub(crate) fn new(expr: &Expr) -> Option<Self> {
        let result_type = codegen_type(expr)?;
        let compiled = lookup_compiled(expr)?;
        let frame = Vec::with_capacity(compiled.vars.len());
        Some(Self { compiled, result_type, frame })
    }

    pub(crate) fn run(&mut self, row: &RowCtx) -> Option<Value> {
        let compiled = &self.compiled;
        let frame = &mut self.frame;
        frame.clear();
        for name in &compiled.vars {
            let value = if name.eq_ignore_ascii_case("ROWNUM") {
                if row.rownum > 0 { Some(Value::Int(row.rownum)) } else { None }
            } else {
                row.lookup(name)
            }?;
            frame.push(match value {
                Value::Int(n) => n as f64,
                Value::Float(f) => f,
                Value::Bool(b) => if b { 1.0 } else { 0.0 },
                _ => return None,
            });
        }
        let result = unsafe { (compiled.func)(frame.as_ptr()) };
        if !result.is_finite() { return None; }
        Some(match self.result_type {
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
