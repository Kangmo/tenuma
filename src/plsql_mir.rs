// plsql_mir.rs — statement-level MLIR for PL/SQL.
//
// A numeric-only `PlBlock` is lowered into a control-flow MIR: a list of
// basic blocks, each a list of instructions. Expressions stay as AST
// `Expr` values (the same forms `mlir::expr` lowers for SQL); the
// statement layer only decides control flow and variable slots. Lowering
// returns `None` for anything outside the numeric subset — SQL
// statements, cursors, routine calls, exception handlers, non-numeric
// variables, non-codegen-able expressions, `RETURN`/`RAISE`, nested
// blocks — which use the general-purpose native compiler instead.
//
// `ExitLoop` is emitted during lowering and resolved to a `Jump` to the
// innermost loop's end block by a fixup pass before the program is
// returned, so code generation only ever sees jumps.

use crate::codegen::{codegen_type, NumType};
use crate::sql::ast::Expr;
use crate::sql::plsql::{PlBlock, PlDeclKind, PlStmt};

#[derive(Debug, Clone)]
pub enum MirInstr {
    /// Declaration initialisation; `None` means an uninitialised
    /// (NULL) slot.
    Init { variable: String, expr: Option<Expr> },
    Assign { variable: String, expr: Expr },
    PutLine(Expr),
    Jump(usize),
    /// Evaluate the condition; fall through when true, jump when false.
    JumpIfFalse { condition: Expr, target: usize },
    /// Resolved to `Jump` by the lowering fixup pass.
    ExitLoop,
    /// Each loop activation gets a fresh counter. Test only after the
    /// condition succeeds, so the terminating check costs no iteration.
    ResetIterations(usize),
    IterationGuard(usize),
    /// Evaluate both bounds once (truncated toward zero), remember them
    /// in the hidden low/high slots, and set the loop variable to the
    /// first iteration value.
    ForInit {
        variable: String,
        low: Expr,
        high: Expr,
        reverse: bool,
        low_slot: String,
        high_slot: String,
    },
    /// Step the loop variable by one (forward) or minus one (reverse).
    ForStep { variable: String, reverse: bool },
}

#[derive(Debug, Clone)]
pub struct MirBlock {
    pub instrs: Vec<MirInstr>,
}

#[derive(Debug, Clone)]
pub struct MirProgram {
    /// Frame layout: one f64 slot per variable, in first-use order,
    /// including hidden FOR-bound slots.
    pub variables: Vec<String>,
    pub blocks: Vec<MirBlock>,
}

/// Declaration types that map onto the numeric f64 frame.
fn is_numeric_type(ty: &str) -> bool {
    matches!(
        ty.to_uppercase().as_str(),
        "NUMBER" | "INT" | "INTEGER" | "SMALLINT" | "BIGINT" | "DECIMAL"
            | "NUMERIC" | "FLOAT" | "REAL" | "DOUBLE" | "BINARY_DOUBLE"
            | "BINARY_INTEGER" | "PLS_INTEGER"
    )
}

struct Builder {
    blocks: Vec<Vec<MirInstr>>,
    current: usize,
    variables: Vec<String>,
    /// Uppercase names visible at the current point (declarations so
    /// far plus enclosing FOR variables).
    scope: Vec<String>,
    constants: Vec<String>,
    loop_ends: Vec<usize>,
    /// (block, instruction index, loop end block) for `ExitLoop`.
    exit_fixups: Vec<(usize, usize, usize)>,
    hidden_counter: usize,
}

impl Builder {
    fn start_loop(&mut self) -> usize {
        let slot = self.variables.len();
        self.variables.push(format!("\0ITERATIONS_{slot}"));
        self.emit(MirInstr::ResetIterations(slot));
        slot
    }

    fn new_block(&mut self) -> usize {
        self.blocks.push(Vec::new());
        self.blocks.len() - 1
    }

    fn emit(&mut self, instr: MirInstr) {
        self.blocks[self.current].push(instr);
    }

    fn emit_jump_if_false(&mut self, condition: Expr) -> (usize, usize) {
        self.blocks[self.current].push(MirInstr::JumpIfFalse {
            condition,
            target: usize::MAX,
        });
        let index = self.blocks[self.current].len() - 1;
        (self.current, index)
    }

    fn patch_jump_if_false(&mut self, at: (usize, usize), target: usize) {
        if let MirInstr::JumpIfFalse { target: slot, .. } = &mut self.blocks[at.0][at.1] {
            *slot = target;
        }
    }

    fn emit_jump(&mut self) -> (usize, usize) {
        self.blocks[self.current].push(MirInstr::Jump(usize::MAX));
        let index = self.blocks[self.current].len() - 1;
        (self.current, index)
    }

    fn patch_jump(&mut self, at: (usize, usize), target: usize) {
        if let MirInstr::Jump(slot) = &mut self.blocks[at.0][at.1] {
            *slot = target;
        }
    }

    fn declare_variable(&mut self, name: &str) {
        if !self.variables.iter().any(|v| v.eq_ignore_ascii_case(name)) {
            self.variables.push(name.to_string());
        }
        self.scope.push(name.to_uppercase());
    }

    fn in_scope(&self, name: &str) -> bool {
        self.scope.iter().any(|v| v.eq_ignore_ascii_case(name))
    }

    fn is_constant(&self, name: &str) -> bool {
        self.constants.iter().any(|v| v.eq_ignore_ascii_case(name))
    }

    /// Check an expression is codegen-able and only references
    /// in-scope variables. Value positions reject boolean results
    /// (a stored 1.0/0.0 would print as a number, not `true`/`false`).
    fn check_expr(&self, expr: &Expr, value_position: bool) -> bool {
        match codegen_type(expr) {
            Some(NumType::Bool) if value_position => return false,
            Some(_) => {}
            None => return false,
        }
        self.check_expr_columns(expr)
    }

    fn check_expr_columns(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Lit(value) => !value.is_wide_integer(),
            Expr::Col(name) => !name.contains('.') && self.in_scope(name),
            Expr::Bin { left, right, .. } => {
                self.check_expr_columns(left) && self.check_expr_columns(right)
            }
            Expr::Un { inner, .. } => self.check_expr_columns(inner),
            Expr::Call { name, args, .. } => {
                // The shared emitter only supports one-argument ROUND.
                if name == "ROUND" && args.len() != 1 {
                    return false;
                }
                args.iter().all(|arg| self.check_expr_columns(arg))
            }
            _ => true, // codegen_type already rejected other shapes.
        }
    }

    fn lower_statements(&mut self, statements: &[PlStmt]) -> Result<(), ()> {
        for statement in statements {
            self.lower_statement(statement)?;
        }
        Ok(())
    }

    fn lower_statement(&mut self, statement: &PlStmt) -> Result<(), ()> {
        match statement {
            PlStmt::Assign { target, value } => {
                if !self.in_scope(target) || self.is_constant(target) {
                    return Err(());
                }
                if !self.check_expr(value, true) {
                    return Err(());
                }
                self.emit(MirInstr::Assign {
                    variable: target.clone(),
                    expr: value.clone(),
                });
                Ok(())
            }
            PlStmt::PutLine(expr) => {
                if !self.check_expr(expr, true) {
                    return Err(());
                }
                self.emit(MirInstr::PutLine(expr.clone()));
                Ok(())
            }
            PlStmt::Null => Ok(()),
            PlStmt::If { branches, else_body } => self.lower_if(branches, else_body),
            PlStmt::Case { selector, branches, else_body } => {
                self.lower_case(selector, branches, else_body)
            }
            PlStmt::While { condition, body } => {
                if !self.check_expr(condition, false) {
                    return Err(());
                }
                let counter = self.start_loop();
                let header = self.new_block();
                self.emit(MirInstr::Jump(header));
                self.current = header;
                let jump = self.emit_jump_if_false(condition.clone());
                let body_block = self.new_block();
                let end_block = self.new_block();
                self.patch_jump_if_false(jump, end_block);
                // Jump explicitly: the body block is not guaranteed
                // to be the next block in layout order.
                self.emit(MirInstr::Jump(body_block));
                self.current = body_block;
                self.emit(MirInstr::IterationGuard(counter));
                self.loop_ends.push(end_block);
                self.lower_statements(body)?;
                self.loop_ends.pop();
                self.emit(MirInstr::Jump(header));
                self.finish_loop_end(end_block);
                Ok(())
            }
            PlStmt::Loop { body } => {
                let counter = self.start_loop();
                let body_block = self.new_block();
                self.emit(MirInstr::Jump(body_block));
                self.current = body_block;
                self.emit(MirInstr::IterationGuard(counter));
                let end_block = self.new_block();
                self.loop_ends.push(end_block);
                self.lower_statements(body)?;
                self.loop_ends.pop();
                self.emit(MirInstr::Jump(body_block));
                self.finish_loop_end(end_block);
                Ok(())
            }
            PlStmt::For {
                variable,
                low,
                high,
                reverse,
                body,
            } => {
                // The unboxed frame has a single slot per name. The general
                // native ABI supplies a nested frame for a shadowed index.
                if self.in_scope(variable) || !self.check_expr(low, true) || !self.check_expr(high, true) {
                    return Err(());
                }
                let hidden = self.hidden_counter;
                self.hidden_counter += 1;
                let low_slot = format!("\0FOR_LOW_{hidden}");
                let high_slot = format!("\0FOR_HIGH_{hidden}");
                for slot in [&low_slot, &high_slot] {
                    if !self.variables.iter().any(|v| v == slot) {
                        self.variables.push(slot.clone());
                    }
                }
                if !self.variables.iter().any(|v| v.eq_ignore_ascii_case(variable)) {
                    self.variables.push(variable.clone());
                }
                // Initialisation belongs to the current basic block. A new
                // block may be separated from it by an outer loop's exit.
                let counter = self.start_loop();
                self.emit(MirInstr::ForInit {
                    variable: variable.clone(),
                    low: low.clone(),
                    high: high.clone(),
                    reverse: *reverse,
                    low_slot: low_slot.clone(),
                    high_slot: high_slot.clone(),
                });
                let header = self.new_block();
                self.emit(MirInstr::Jump(header));
                self.current = header;
                let bound_slot = if *reverse { &low_slot } else { &high_slot };
                let condition = Expr::Bin {
                    op: if *reverse { ">=" } else { "<=" }.to_string(),
                    left: Box::new(Expr::Col(variable.clone())),
                    right: Box::new(Expr::Col(bound_slot.clone())),
                };
                let jump = self.emit_jump_if_false(condition);
                let body_block = self.new_block();
                let end_block = self.new_block();
                self.patch_jump_if_false(jump, end_block);
                // Jump explicitly: the body block is not guaranteed
                // to be the next block in layout order.
                self.emit(MirInstr::Jump(body_block));
                self.current = body_block;
                self.emit(MirInstr::IterationGuard(counter));
                self.loop_ends.push(end_block);
                let scope_depth = self.scope.len();
                self.scope.push(variable.to_uppercase());
                let result = self.lower_statements(body);
                self.scope.truncate(scope_depth);
                self.loop_ends.pop();
                result?;
                self.emit(MirInstr::ForStep {
                    variable: variable.clone(),
                    reverse: *reverse,
                });
                self.emit(MirInstr::Jump(header));
                self.finish_loop_end(end_block);
                Ok(())
            }
            PlStmt::Exit { condition } => {
                let Some(&end_block) = self.loop_ends.last() else {
                    return Err(());
                };
                match condition {
                    None => {
                        self.emit(MirInstr::ExitLoop);
                        let index = self.blocks[self.current].len() - 1;
                        self.exit_fixups.push((self.current, index, end_block));
                        Ok(())
                    }
                    Some(condition) => {
                        if !self.check_expr(condition, false) {
                            return Err(());
                        }
                        let jump = self.emit_jump_if_false(condition.clone());
                        let next_block = self.new_block();
                        self.patch_jump_if_false(jump, next_block);
                        self.emit(MirInstr::ExitLoop);
                        let index = self.blocks[self.current].len() - 1;
                        self.exit_fixups.push((self.current, index, end_block));
                        self.current = next_block;
                        Ok(())
                    }
                }
            }
            // SQL, SELECT INTO, calls, cursors, RETURN, RAISE and
            // nested blocks use the general native ABI.
            _ => Err(()),
        }
    }

    /// End a loop whose `end_block` was allocated before the body
    /// was lowered. That block sits in the middle of the layout, so
    /// following statements must not be emitted into it (they would
    /// fall through into body blocks). Turn it into a trampoline to a
    /// fresh continuation block and continue lowering there; header
    /// exits and `EXIT` fixups still target `end_block`.
    fn finish_loop_end(&mut self, end_block: usize) {
        let continuation_block = self.new_block();
        self.blocks[end_block].push(MirInstr::Jump(continuation_block));
        self.current = continuation_block;
    }

    fn lower_if(
        &mut self,
        branches: &[(Expr, Vec<PlStmt>)],
        else_body: &Option<Vec<PlStmt>>,
    ) -> Result<(), ()> {
        let mut merge_fixups = Vec::new();
        for (condition, body) in branches {
            if !self.check_expr(condition, false) {
                return Err(());
            }
            let jump = self.emit_jump_if_false(condition.clone());
            // Jump explicitly to the true block: it is not
            // guaranteed to be the next block in layout order (an
            // enclosing loop pre-allocates its end block before the
            // body is lowered, so fall-through would land there).
            let true_block = self.new_block();
            let false_block = self.new_block();
            self.patch_jump_if_false(jump, false_block);
            self.emit(MirInstr::Jump(true_block));
            self.current = true_block;
            self.lower_statements(body)?;
            merge_fixups.push(self.emit_jump());
            self.current = false_block;
        }
        if let Some(else_body) = else_body {
            self.lower_statements(else_body)?;
        }
        let merge_block = self.new_block();
        for fixup in merge_fixups {
            self.patch_jump(fixup, merge_block);
        }
        self.current = merge_block;
        Ok(())
    }

    fn lower_case(
        &mut self,
        selector: &Option<Expr>,
        branches: &[(Expr, Vec<PlStmt>)],
        else_body: &Option<Vec<PlStmt>>,
    ) -> Result<(), ()> {
        let Some(selector_expression) = selector else {
            return self.lower_if(branches, else_body);
        };
        // Simple CASE reuses the IF chain: each WHEN value becomes an
        // `=` test against the selector. `lower_if` runs `check_expr`
        // on every synthesized condition, so a non-numeric selector or
        // WHEN value rejects the whole block and the caller falls back
        // to the general native ABI. The compiled
        // subset is side-effect free, so re-testing the selector per
        // branch is equivalent to evaluating it once.
        let equality_branches: Vec<(Expr, Vec<PlStmt>)> = branches
            .iter()
            .map(|(when_expression, body)| {
                let equality_condition = Expr::Bin {
                    op: "=".to_string(),
                    left: Box::new(selector_expression.clone()),
                    right: Box::new(when_expression.clone()),
                };
                (equality_condition, body.clone())
            })
            .collect();
        self.lower_if(&equality_branches, else_body)
    }
}

/// Lower a `PlBlock` into statement MIR, or `None` when the block is
/// outside the numeric compiled subset.
pub fn lower(block: &PlBlock) -> Option<MirProgram> {
    if !block.handlers.is_empty() {
        return None;
    }
    let mut builder = Builder {
        blocks: Vec::new(),
        current: 0,
        variables: Vec::new(),
        scope: Vec::new(),
        constants: Vec::new(),
        loop_ends: Vec::new(),
        exit_fixups: Vec::new(),
        hidden_counter: 0,
    };
    builder.new_block();
    for declaration in &block.declarations {
        if declaration.kind != PlDeclKind::Variable || !is_numeric_type(&declaration.ty) {
            return None;
        }
        if let Some(default) = &declaration.default {
            if !builder.check_expr(default, true) {
                return None;
            }
        }
        builder.emit(MirInstr::Init {
            variable: declaration.name.clone(),
            expr: declaration.default.clone(),
        });
        builder.declare_variable(&declaration.name);
        if declaration.is_constant {
            builder.constants.push(declaration.name.to_uppercase());
        }
    }
    builder.lower_statements(&block.body).ok()?;
    for (block_index, instr_index, end_block) in builder.exit_fixups {
        builder.blocks[block_index][instr_index] = MirInstr::Jump(end_block);
    }
    Some(MirProgram {
        variables: builder.variables,
        blocks: builder
            .blocks
            .into_iter()
            .map(|instrs| MirBlock { instrs })
            .collect(),
    })
}
