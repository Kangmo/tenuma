// plsql_codegen.rs — x86-64 machine-code generation for numeric PL/SQL
// blocks (statement-level MLIR, see plsql_mir.rs).
//
// The generated function takes a mutable f64 frame (one slot per
// variable, in MIR order), a `DBMS_OUTPUT.PUT_LINE` callback, and a
// context pointer, and returns 0 on success or 1 to abort (division by
// zero, loop-iteration cap). An abort discards the partial output and
// the caller re-runs the block through the `PlExecutor` interpreter,
// so compiled and interpreted behaviour agree. NaN is the NULL
// sentinel: it propagates through arithmetic and is falsy in
// conditions, matching the interpreter's NULL rules for numeric
// expressions.
//
// Frame pointer, callback and context live in the callee-saved
// registers rbx, r12 and r13, so libm calls from generated code cannot
// clobber them. Operands use the same push/pop stack discipline as
// `codegen.rs`. Compiled blocks are cached by block Debug key and the
// mappings live for the process lifetime, as in `codegen.rs`.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::plsql_mir::{lower, MirInstr, MirProgram};
use crate::sql::ast::Expr;
use crate::sql::plsql::{PlBlock, MAX_LOOP_ITERATIONS};

#[repr(C)]
struct BlockContext {
    output: *mut Vec<String>,
    iteration_counter: i64,
}

type PutLineCallback = extern "C" fn(*mut BlockContext, f64);
type BlockFn = unsafe extern "C" fn(*mut f64, PutLineCallback, *mut BlockContext) -> i64;

extern "C" {
    fn fmod(x: f64, y: f64) -> f64;
    fn pow(x: f64, y: f64) -> f64;
    fn floor(x: f64) -> f64;
    fn ceil(x: f64) -> f64;
    fn round(x: f64) -> f64;
}

const NAN_BITS: u64 = 0x7FF8_0000_0000_0000;

/// Integral values print as integers; other values use the same
/// 15-decimal form as `Value::Float::to_text`; NaN (NULL) prints as an
/// empty line, as the interpreter does for NULL.
extern "C" fn put_line_callback(context: *mut BlockContext, value: f64) {
    unsafe {
        let context = &mut *context;
        let line = if value.is_nan() {
            String::new()
        } else if value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
            (value as i64).to_string()
        } else {
            format!("{:.15}", value)
        };
        (*context.output).push(line);
    }
}

fn slot_index(variables: &[String], name: &str) -> usize {
    variables
        .iter()
        .position(|v| v.eq_ignore_ascii_case(name))
        .unwrap_or(0)
}

struct StmtEmitter {
    bytes: Vec<u8>,
    /// Operand pushes currently on the machine stack (for 16-byte
    /// stack alignment at calls).
    stack_slots: usize,
    block_offsets: Vec<usize>,
    /// (rel32 position, target block) for jumps to other blocks.
    jump_fixups: Vec<(usize, usize)>,
    /// rel32 positions that must target the abort sequence.
    abort_fixups: Vec<usize>,
}

impl StmtEmitter {
    fn emit(&mut self, byte: u8) {
        self.bytes.push(byte);
    }

    fn emit_all(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }

    fn emit_u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    fn emit_u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    /// Emit a rel32 placeholder for a conditional jump and return the
    /// position of the rel32 field.
    fn emit_jcc_placeholder(&mut self, condition_code: u8) -> usize {
        self.emit_all(&[0x0F, condition_code]);
        let position = self.bytes.len();
        self.emit_u32(0);
        position
    }

    /// Emit an unconditional rel32 jump placeholder; returns the
    /// position of the rel32 field.
    fn emit_jmp_placeholder(&mut self) -> usize {
        self.emit(0xE9);
        let position = self.bytes.len();
        self.emit_u32(0);
        position
    }

    fn patch_rel32(&mut self, position: usize, target_offset: usize) {
        let displacement = target_offset as i64 - (position as i64 + 4);
        let bytes = (displacement as i32).to_le_bytes();
        self.bytes[position..position + 4].copy_from_slice(&bytes);
    }

    fn load_double_into(&mut self, register: u8, value: f64) {
        self.emit_all(&[0x48, 0xB8]); // mov rax, imm64
        self.emit_u64(value.to_bits());
        self.emit_all(&[0x66, 0x48, 0x0F, 0x6E, 0xC0 | (register << 3)]); // movq xmm{reg}, rax
    }

    fn load_double(&mut self, value: f64) {
        self.load_double_into(0, value);
    }

    fn load_int(&mut self, value: i64) {
        self.emit_all(&[0x48, 0xB8]); // mov rax, imm64
        self.emit_u64(value as u64);
        self.emit_all(&[0xF2, 0x48, 0x0F, 0x2A, 0xC0]); // cvtsi2sd xmm0, rax
    }

    fn load_slot(&mut self, index: usize) {
        self.emit_all(&[0xF2, 0x0F, 0x10, 0x83]); // movsd xmm0, [rbx + disp32]
        self.emit_u32((index * 8) as u32);
    }

    fn store_slot(&mut self, index: usize) {
        self.emit_all(&[0xF2, 0x0F, 0x11, 0x83]); // movsd [rbx + disp32], xmm0
        self.emit_u32((index * 8) as u32);
    }

    fn push(&mut self) {
        self.emit_all(&[0x48, 0x83, 0xEC, 0x08]); // sub rsp, 8
        self.emit_all(&[0xF2, 0x0F, 0x11, 0x04, 0x24]); // movsd [rsp], xmm0
        self.stack_slots += 1;
    }

    fn pop_into_xmm0(&mut self) {
        self.emit_all(&[0xF2, 0x0F, 0x10, 0x04, 0x24]); // movsd xmm0, [rsp]
        self.emit_all(&[0x48, 0x83, 0xC4, 0x08]); // add rsp, 8
        self.stack_slots -= 1;
    }

    /// Convert xmm{reg} to 0.0/1.0 (nonzero test against 0.0; NaN
    /// compares unordered and becomes 0.0, i.e. falsy).
    fn normalize(&mut self, register: u8) {
        self.emit_all(&[0x66, 0x0F, 0xEF, 0xD2]); // pxor xmm2, xmm2
        self.emit_all(&[0x66, 0x0F, 0x2F, 0xD0 | (register & 7)]); // comisd xmm{reg}, xmm2
        self.emit_all(&[0x0F, 0x95, 0xC0, 0x0F, 0xB6, 0xC0, 0xF2, 0x48, 0x0F, 0x2A, 0xC0 | ((register & 7) << 3)]);
    }

    /// Call a libm function by absolute address, keeping rsp 16-byte
    /// aligned (the prologue leaves rsp aligned, so an odd number of
    /// operand pushes needs a padding slot).
    fn call_libm(&mut self, address: usize) {
        let pad = self.stack_slots % 2 == 1;
        if pad {
            self.emit_all(&[0x48, 0x83, 0xEC, 0x08]);
        }
        self.emit_all(&[0x48, 0xB8]);
        self.emit_u64(address as u64);
        self.emit_all(&[0xFF, 0xD0]); // call rax
        if pad {
            self.emit_all(&[0x48, 0x83, 0xC4, 0x08]);
        }
    }

    /// Comparison in xmm0 (left) vs xmm1 (right) producing 0.0/1.0.
    /// An unordered comparison (a NaN operand) yields 0.0, matching
    /// the interpreter where a NULL comparison is never true.
    fn emit_comparison(&mut self, op: &str) {
        self.emit_all(&[0x66, 0x0F, 0x2F, 0xC1]); // comisd xmm0, xmm1
        let unordered_jump = self.emit_jcc_placeholder(0x8A); // jp Lnan
        let condition_code: u8 = match op {
            "=" => 0x94,
            "<>" => 0x95,
            "<" => 0x92,
            "<=" => 0x96,
            ">" => 0x97,
            _ => 0x93,
        };
        self.emit_all(&[
            0x0F, condition_code, 0xC0, 0x0F, 0xB6, 0xC0, 0xF2, 0x48, 0x0F, 0x2A, 0xC0,
        ]); // setcc al; movzx eax, al; cvtsi2sd xmm0, rax
        let done_jump = self.emit_jmp_placeholder();
        let nan_offset = self.bytes.len();
        self.patch_rel32(unordered_jump, nan_offset);
        self.load_double(f64::from_bits(NAN_BITS));
        self.patch_rel32(done_jump, self.bytes.len());
    }

    fn emit_expr(&mut self, expr: &Expr, variables: &[String]) {
        match expr {
            Expr::Lit(crate::sql::ast::Value::Int(n)) => self.load_int(*n),
            Expr::Lit(crate::sql::ast::Value::Float(f)) => self.load_double(*f),
            Expr::Lit(crate::sql::ast::Value::Bool(b)) => {
                self.load_double(if *b { 1.0 } else { 0.0 })
            }
            Expr::Col(name) => self.load_slot(slot_index(variables, name)),
            Expr::Un { op, inner } => match op.as_str() {
                "-" => {
                    self.emit_expr(inner, variables);
                    self.load_double_into(1, -0.0);
                    self.emit_all(&[0x66, 0x0F, 0x57, 0xC1]); // xorpd xmm0, xmm1
                }
                "not" => {
                    self.emit_expr(inner, variables);
                    self.emit_all(&[0x66, 0x0F, 0x2F, 0xC0]); // comisd xmm0, xmm0
                    let nan_jump = self.emit_jcc_placeholder(0x8A); // jp Lnan
                    self.normalize(0);
                    self.load_double_into(1, 1.0);
                    self.emit_all(&[0xF2, 0x0F, 0x5C, 0xC8]); // subsd xmm1, xmm0
                    self.emit_all(&[0xF2, 0x0F, 0x10, 0xC1]); // movsd xmm0, xmm1
                    let done_jump = self.emit_jmp_placeholder();
                    let nan_offset = self.bytes.len();
                    self.patch_rel32(nan_jump, nan_offset);
                    self.load_double(f64::from_bits(NAN_BITS));
                    self.patch_rel32(done_jump, self.bytes.len());
                }
                _ => {}
            },
            Expr::Bin { op, left, right } => {
                self.emit_expr(left, variables);
                self.push();
                self.emit_expr(right, variables);
                self.emit_all(&[0xF2, 0x0F, 0x10, 0xC8]); // movsd xmm1, xmm0
                self.pop_into_xmm0();
                match op.as_str() {
                    "+" => self.emit_all(&[0xF2, 0x0F, 0x58, 0xC1]), // addsd
                    "-" => self.emit_all(&[0xF2, 0x0F, 0x5C, 0xC1]), // subsd
                    "*" => self.emit_all(&[0xF2, 0x0F, 0x59, 0xC1]), // mulsd
                    "/" => {
                        // A zero divisor aborts to the interpreter,
                        // which raises ZERO_DIVIDE.
                        self.emit_all(&[0x66, 0x0F, 0xEF, 0xD2]); // pxor xmm2, xmm2
                        self.emit_all(&[0x66, 0x0F, 0x2F, 0xCA]); // comisd xmm1, xmm2
                        let unordered_jump = self.emit_jcc_placeholder(0x8A); // jp Ldiv
                        let nonzero_jump = self.emit_jcc_placeholder(0x85); // jne Ldiv
                        let abort_jump = self.emit_jmp_placeholder();
                        self.abort_fixups.push(abort_jump);
                        let div_offset = self.bytes.len();
                        self.patch_rel32(unordered_jump, div_offset);
                        self.patch_rel32(nonzero_jump, div_offset);
                        self.emit_all(&[0xF2, 0x0F, 0x5E, 0xC1]); // divsd xmm0, xmm1
                    }
                    "%" => self.call_libm(fmod as usize),
                    "**" => self.call_libm(pow as usize),
                    "=" | "<>" | "<" | ">" | "<=" | ">=" => self.emit_comparison(op),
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
                    self.emit_expr(&args[0], variables);
                    self.load_double_into(1, f64::from_bits(0x7FFF_FFFF_FFFF_FFFF));
                    self.emit_all(&[0x66, 0x0F, 0x54, 0xC8]); // andpd xmm0, xmm1
                }
                "SQRT" => {
                    self.emit_expr(&args[0], variables);
                    self.emit_all(&[0xF2, 0x0F, 0x51, 0xC0]); // sqrtsd xmm0, xmm0
                }
                "FLOOR" | "CEIL" | "ROUND" => {
                    self.emit_expr(&args[0], variables);
                    let address = match name.as_str() {
                        "FLOOR" => floor as usize,
                        "CEIL" => ceil as usize,
                        _ => round as usize,
                    };
                    self.call_libm(address);
                }
                "POWER" => {
                    self.emit_expr(&args[0], variables);
                    self.push();
                    self.emit_expr(&args[1], variables);
                    self.emit_all(&[0xF2, 0x0F, 0x10, 0xC8]); // movsd xmm1, xmm0
                    self.pop_into_xmm0();
                    self.call_libm(pow as usize);
                }
                "MOD" => {
                    self.emit_expr(&args[0], variables);
                    self.push();
                    self.emit_expr(&args[1], variables);
                    self.emit_all(&[0xF2, 0x0F, 0x10, 0xC8]);
                    self.pop_into_xmm0();
                    self.call_libm(fmod as usize);
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn emit_iteration_guard(&mut self) {
        self.emit_all(&[0x49, 0x8B, 0x45, 0x08]); // mov rax, [r13+8]
        self.emit_all(&[0x48, 0xFF, 0xC0]); // inc rax
        self.emit_all(&[0x49, 0x89, 0x45, 0x08]); // mov [r13+8], rax
        self.emit_all(&[0x48, 0x3D]); // cmp rax, imm32
        self.emit_u32(MAX_LOOP_ITERATIONS as u32);
        let abort_jump = self.emit_jcc_placeholder(0x8F); // jg abort
        self.abort_fixups.push(abort_jump);
    }

    fn emit_truncate_to_integer(&mut self) {
        self.emit_all(&[0xF2, 0x48, 0x0F, 0x2C, 0xC0]); // cvttsd2si rax, xmm0
        self.emit_all(&[0xF2, 0x48, 0x0F, 0x2A, 0xC0]); // cvtsi2sd xmm0, rax
    }

    fn emit_instr(&mut self, instr: &MirInstr, variables: &[String]) {
        match instr {
            MirInstr::Init { variable, expr } => match expr {
                Some(expr) => {
                    self.emit_expr(expr, variables);
                    self.store_slot(slot_index(variables, variable));
                }
                None => {
                    self.load_double(f64::from_bits(NAN_BITS));
                    self.store_slot(slot_index(variables, variable));
                }
            },
            MirInstr::Assign { variable, expr } => {
                self.emit_expr(expr, variables);
                self.store_slot(slot_index(variables, variable));
            }
            MirInstr::PutLine(expr) => {
                self.emit_expr(expr, variables);
                let pad = self.stack_slots % 2 == 1;
                if pad {
                    self.emit_all(&[0x48, 0x83, 0xEC, 0x08]);
                }
                self.emit_all(&[0x4C, 0x89, 0xEF]); // mov rdi, r13
                self.emit_all(&[0x4C, 0x89, 0xE0]); // mov rax, r12
                self.emit_all(&[0xFF, 0xD0]); // call rax
                if pad {
                    self.emit_all(&[0x48, 0x83, 0xC4, 0x08]);
                }
            }
            MirInstr::Jump(target) => {
                let position = self.emit_jmp_placeholder();
                self.jump_fixups.push((position, *target));
            }
            MirInstr::JumpIfFalse { condition, target } => {
                self.emit_expr(condition, variables);
                self.emit_all(&[0x66, 0x0F, 0xEF, 0xD2]); // pxor xmm2, xmm2
                self.emit_all(&[0x66, 0x0F, 0x2F, 0xC2]); // comisd xmm0, xmm2
                let unordered_jump = self.emit_jcc_placeholder(0x8A); // jp Lfalse
                let true_jump = self.emit_jcc_placeholder(0x85); // jne Lnext
                let false_jump = self.emit_jmp_placeholder();
                self.jump_fixups.push((unordered_jump, *target));
                self.jump_fixups.push((false_jump, *target));
                self.patch_rel32(true_jump, self.bytes.len());
            }
            MirInstr::ExitLoop => {} // resolved to Jump by the MIR fixup pass
            MirInstr::IterationGuard => self.emit_iteration_guard(),
            MirInstr::ForInit {
                variable,
                low,
                high,
                reverse,
                low_slot,
                high_slot,
            } => {
                self.emit_expr(low, variables);
                self.emit_truncate_to_integer();
                self.store_slot(slot_index(variables, low_slot));
                self.emit_expr(high, variables);
                self.emit_truncate_to_integer();
                self.store_slot(slot_index(variables, high_slot));
                let first = if *reverse { high_slot } else { low_slot };
                self.load_slot(slot_index(variables, first));
                self.store_slot(slot_index(variables, variable));
            }
            MirInstr::ForStep { variable, reverse } => {
                self.load_slot(slot_index(variables, variable));
                self.load_double_into(1, 1.0);
                if *reverse {
                    self.emit_all(&[0xF2, 0x0F, 0x5C, 0xC1]); // subsd xmm0, xmm1
                } else {
                    self.emit_all(&[0xF2, 0x0F, 0x58, 0xC1]); // addsd xmm0, xmm1
                }
                self.store_slot(slot_index(variables, variable));
            }
        }
    }
}

fn emit_program(program: &MirProgram) -> Vec<u8> {
    let mut emitter = StmtEmitter {
        bytes: Vec::new(),
        stack_slots: 0,
        block_offsets: Vec::new(),
        jump_fixups: Vec::new(),
        abort_fixups: Vec::new(),
    };
    // Prologue: save callee-saved registers, keep frame/callback/context.
    emitter.emit_all(&[0x53]); // push rbx
    emitter.emit_all(&[0x41, 0x54]); // push r12
    emitter.emit_all(&[0x41, 0x55]); // push r13
    emitter.emit_all(&[0x48, 0x89, 0xFB]); // mov rbx, rdi
    emitter.emit_all(&[0x4C, 0x8B, 0xE6]); // mov r12, rsi
    emitter.emit_all(&[0x4C, 0x8B, 0xEA]); // mov r13, rdx
    for block in &program.blocks {
        emitter.block_offsets.push(emitter.bytes.len());
        for instr in &block.instrs {
            emitter.emit_instr(instr, &program.variables);
        }
    }
    // Success return, then the abort path, then the shared epilogue.
    emitter.emit_all(&[0x48, 0xC7, 0xC0]);
    emitter.emit_u32(0); // mov rax, 0
    let epilogue_jump = emitter.emit_jmp_placeholder();
    let abort_offset = emitter.bytes.len();
    emitter.emit_all(&[0x48, 0xC7, 0xC0]);
    emitter.emit_u32(1); // mov rax, 1
    let epilogue_offset = emitter.bytes.len();
    emitter.patch_rel32(epilogue_jump, epilogue_offset);
    emitter.emit_all(&[0x41, 0x5D]); // pop r13
    emitter.emit_all(&[0x41, 0x5C]); // pop r12
    emitter.emit_all(&[0x5B]); // pop rbx
    emitter.emit(0xC3); // ret
    for (position, target) in emitter.jump_fixups {
        let target_offset = emitter.block_offsets[target];
        let displacement = target_offset as i64 - (position as i64 + 4);
        let bytes = (displacement as i32).to_le_bytes();
        emitter.bytes[position..position + 4].copy_from_slice(&bytes);
    }
    for position in emitter.abort_fixups {
        let displacement = abort_offset as i64 - (position as i64 + 4);
        let bytes = (displacement as i32).to_le_bytes();
        emitter.bytes[position..position + 4].copy_from_slice(&bytes);
    }
    emitter.bytes
}

struct CompiledBlock {
    func: BlockFn,
    variables: Vec<String>,
}

static CACHE: Mutex<Option<HashMap<String, CompiledBlock>>> = Mutex::new(None);

fn compile(program: &MirProgram) -> Option<CompiledBlock> {
    let bytes = emit_program(program);
    unsafe {
        let page = 4096usize;
        let size = ((bytes.len() + page - 1) / page) * page;
        let ptr = libc::mmap(
            std::ptr::null_mut(),
            size,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        );
        if ptr == libc::MAP_FAILED {
            return None;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
        if libc::mprotect(ptr, size, libc::PROT_READ | libc::PROT_EXEC) != 0 {
            return None;
        }
        Some(CompiledBlock {
            func: std::mem::transmute(ptr),
            variables: program.variables.clone(),
        })
    }
}

fn lookup_compiled(block: &PlBlock, program: &MirProgram) -> Option<CompiledBlock> {
    let key = format!("{:?}", block);
    let mut cache = CACHE.lock().ok()?;
    if let Some(compiled) = cache.as_ref().and_then(|c| c.get(&key)) {
        return Some(CompiledBlock {
            func: compiled.func,
            variables: compiled.variables.clone(),
        });
    }
    let compiled = compile(program)?;
    if let Some(map) = cache.as_mut() {
        map.insert(key, CompiledBlock {
            func: compiled.func,
            variables: compiled.variables.clone(),
        });
    } else {
        let mut map = HashMap::new();
        map.insert(key, CompiledBlock {
            func: compiled.func,
            variables: compiled.variables.clone(),
        });
        *cache = Some(map);
    }
    Some(compiled)
}

/// Try to run a PL/SQL block as generated machine code. Returns `None`
/// when the block is outside the numeric compiled subset or the
/// generated code aborts (division by zero, iteration cap) — the
/// caller then executes it with the interpreter instead.
pub fn try_execute_compiled(block: &PlBlock) -> Option<String> {
    let program = lower(block)?;
    let compiled = lookup_compiled(block, &program)?;
    let mut frame = vec![f64::from_bits(NAN_BITS); compiled.variables.len()];
    let mut output: Vec<String> = Vec::new();
    let mut context = BlockContext {
        output: &mut output as *mut Vec<String>,
        iteration_counter: 0,
    };
    let status = unsafe { (compiled.func)(frame.as_mut_ptr(), put_line_callback, &mut context as *mut BlockContext) };
    if status != 0 {
        return None;
    }
    Some(if output.is_empty() {
        "PL/SQL procedure successfully completed.".to_string()
    } else {
        output.join("\n")
    })
}

