//! Compile PL/SQL syntax once. Branches, back edges and handler selection
//! are native instructions, with typed runtime calls for database operations.
use super::*;
use crate::jit_emitter::{Emitter, Eval, Label};
use expression::Program as Scalar;

struct Compiler {
    machine: Emitter<BlockContext>,
    done: Label,
    error: Label,
    loop_exit: Option<Label>,
    loop_count: usize,
    operand_size: usize,
}

pub(super) fn compile(block: &PlBlock) -> Result<Program, PlException> {
    let mut machine = Emitter::new();
    let done = machine.label();
    let error = machine.label();
    let mut compiler = Compiler {
        machine,
        done,
        error,
        loop_exit: None,
        loop_count: 0,
        operand_size: 0,
    };
    for declaration in &block.declarations {
        compiler.declare(declaration)?;
    }
    compiler.body(&block.body)?;
    compiler.machine.jump(done);
    compiler.machine.bind(error);
    // A new exception in a handler propagates out of this block.
    compiler.error = done;
    for handler in &block.handlers {
        compiler.handler(handler)?;
    }
    compiler.machine.bind(done);
    let code = compiler.machine.finish()?;
    Ok(Program {
        size: code.size().saturating_add(compiler.operand_size),
        code,
        loop_count: compiler.loop_count,
    })
}

impl Compiler {
    fn scalar(&mut self, expr: &Expr) -> Result<Scalar, PlException> {
        let scalar = Scalar::compile(expr)?;
        self.operand_size = self.operand_size.saturating_add(scalar.size());
        Ok(scalar)
    }

    fn call<F>(&mut self, leaf: F)
    where
        F: Fn(&mut Runtime) -> Eval + Send + Sync + 'static,
    {
        self.machine.call(self.error, leaf);
    }

    fn declare(&mut self, decl: &PlDeclaration) -> Result<(), PlException> {
        let name = decl.name.clone();
        match decl.kind {
            PlDeclKind::Exception => {}
            PlDeclKind::Cursor => {
                let query = decl
                    .cursor_query
                    .clone()
                    .ok_or_else(|| compile_error("missing cursor query"))?;
                let name = name.to_uppercase();
                self.call(move |rt| {
                    let previous = rt
                        .executor
                        .cursors
                        .insert(name.clone(), CursorState::new((*query).clone()));
                    rt.cursor_bindings.push((name.clone(), previous));
                    Ok(true)
                });
            }
            PlDeclKind::Variable => {
                let constant = decl.is_constant;
                let default = decl
                    .default
                    .as_ref()
                    .map(|expr| self.scalar(expr))
                    .transpose()?;
                self.call(move |rt| {
                    let value = match &default {
                        Some(expr) => expr.run(rt.executor, rt.env)?,
                        None => Value::Null,
                    };
                    rt.env.declare(&name, value, constant);
                    Ok(true)
                });
            }
        }
        Ok(())
    }

    fn handler(&mut self, handler: &PlHandler) -> Result<(), PlException> {
        let test = PlHandler {
            names: handler.names.clone(),
            body: Vec::new(),
        };
        let next = self.machine.label();
        self.call(move |rt| {
            if rt
                .pending
                .as_ref()
                .is_some_and(|e| e.matches_handler(&test))
            {
                rt.env.frames.truncate(rt.frame_depth);
                rt.caught = rt.pending.take();
                Ok(true)
            } else {
                Ok(false)
            }
        });
        self.machine.if_false(next);
        self.body(&handler.body)?;
        self.machine.jump(self.done);
        self.machine.bind(next);
        Ok(())
    }

    fn body(&mut self, body: &[PlStmt]) -> Result<(), PlException> {
        for statement in body {
            self.statement(statement)?;
        }
        Ok(())
    }

    fn statement(&mut self, statement: &PlStmt) -> Result<(), PlException> {
        match statement {
            PlStmt::If {
                branches,
                else_body,
            } => self.branches(None, branches, else_body)?,
            PlStmt::Case {
                selector,
                branches,
                else_body,
            } => {
                self.branches(selector.as_ref(), branches, else_body)?;
            }
            PlStmt::Loop { body } => self.while_loop(None, body)?,
            PlStmt::While { condition, body } => self.while_loop(Some(condition), body)?,
            PlStmt::For {
                variable,
                low,
                high,
                reverse,
                body,
            } => {
                self.for_loop(variable, low, high, *reverse, body)?;
            }
            PlStmt::Exit { condition } => {
                let next = self.machine.label();
                if let Some(expr) = condition {
                    self.predicate(expr, next)?;
                }
                if let Some(end) = self.loop_exit {
                    self.machine.jump(end);
                } else {
                    self.call(|rt| {
                        rt.flow = PlFlow::ExitLoop;
                        Ok(true)
                    });
                    self.machine.jump(self.done);
                }
                self.machine.bind(next);
            }
            PlStmt::Block(block) => self.nested(block)?,
            PlStmt::Assign { target, value } => {
                let name = target.clone();
                let value = self.scalar(value)?;
                self.call(move |rt| {
                    let result = value.run(rt.executor, rt.env)?;
                    rt.env.assign(&name, result)?;
                    Ok(true)
                });
            }
            PlStmt::Return(value) => {
                let result = value.as_ref().map(|expr| self.scalar(expr)).transpose()?;
                self.call(move |rt| {
                    rt.flow = PlFlow::Return(
                        result
                            .as_ref()
                            .map(|expr| expr.run(rt.executor, rt.env))
                            .transpose()?,
                    );
                    Ok(true)
                });
                self.machine.jump(self.done);
            }
            PlStmt::Raise(name) => {
                let name = name.clone();
                self.call(move |rt| {
                    Err(match &name {
                        Some(name) => PlException::new(name, ""),
                        None => rt
                            .caught
                            .clone()
                            .unwrap_or_else(|| PlException::new("RAISED_EXCEPTION", "")),
                    })
                });
            }
            PlStmt::PutLine(expr) => {
                let expr = self.scalar(expr)?;
                self.call(move |rt| {
                    let value = expr.run(rt.executor, rt.env)?;
                    rt.executor.output.push(if value.is_null() {
                        String::new()
                    } else {
                        value.to_text()
                    });
                    Ok(true)
                });
            }
            PlStmt::Null => {}
            PlStmt::Sql(statement) => {
                let sql = statement.clone();
                self.call(move |rt| rt.executor.exec_sql_statement(&sql, rt.env).map(|_| true));
            }
            PlStmt::SelectInto { query, targets } => {
                let (query, targets) = (query.clone(), targets.clone());
                self.call(move |rt| {
                    rt.executor
                        .exec_select_into(&query, &targets, rt.env)
                        .map(|_| true)
                });
            }
            PlStmt::Call { name, args } => {
                let (name, args) = (name.clone(), args.clone());
                self.call(move |rt| rt.executor.call_routine(&name, &args, rt.env).map(|_| true));
            }
            PlStmt::OpenCursor(name) => {
                let name = name.clone();
                self.call(move |rt| rt.executor.open_cursor(&name, rt.env).map(|_| true));
            }
            PlStmt::FetchCursor { cursor, targets } => {
                let (cursor, targets) = (cursor.clone(), targets.clone());
                self.call(move |rt| {
                    rt.executor
                        .fetch_cursor(&cursor, &targets, rt.env)
                        .map(|_| true)
                });
            }
            PlStmt::CloseCursor(name) => {
                let name = name.clone();
                self.call(move |rt| rt.executor.close_cursor(&name).map(|_| true));
            }
        }
        Ok(())
    }

    fn nested(&mut self, block: &PlBlock) -> Result<(), PlException> {
        let block = compile(block)?;
        self.operand_size = self.operand_size.saturating_add(block.size);
        self.call(move |rt| {
            rt.flow = block.run(rt.executor, rt.env)?;
            Ok(!matches!(rt.flow, PlFlow::Return(_)))
        });
        self.machine.if_false(self.done);
        let exit = self.loop_exit;
        self.call(move |rt| {
            if matches!(rt.flow, PlFlow::ExitLoop) {
                if exit.is_some() {
                    rt.flow = PlFlow::Normal;
                }
                Ok(false)
            } else {
                Ok(true)
            }
        });
        self.machine.if_false(exit.unwrap_or(self.done));
        Ok(())
    }

    fn predicate(&mut self, expr: &Expr, otherwise: Label) -> Result<(), PlException> {
        let condition = self.scalar(expr)?;
        self.call(move |rt| Ok(truthy(condition.run(rt.executor, rt.env)?)));
        self.machine.if_false(otherwise);
        Ok(())
    }

    fn branches(
        &mut self,
        selector: Option<&Expr>,
        branches: &[(Expr, Vec<PlStmt>)],
        otherwise: &Option<Vec<PlStmt>>,
    ) -> Result<(), PlException> {
        let end = self.machine.label();
        if let Some(selector) = selector {
            let value = self.scalar(selector)?;
            self.call(move |rt| {
                rt.selector = value.run(rt.executor, rt.env)?;
                Ok(true)
            });
        }
        for (test, body) in branches {
            let next = self.machine.label();
            if selector.is_some() {
                let test = self.scalar(test)?;
                self.call(move |rt| {
                    let value = test.run(rt.executor, rt.env)?;
                    Ok(!rt.selector.is_null()
                        && !value.is_null()
                        && cmp_val(&rt.selector, &value).is_eq())
                });
                self.machine.if_false(next);
            } else {
                self.predicate(test, next)?;
            }
            self.body(body)?;
            self.machine.jump(end);
            self.machine.bind(next);
        }
        if let Some(otherwise) = otherwise {
            self.body(otherwise)?;
        }
        self.machine.bind(end);
        Ok(())
    }

    fn loop_body(&mut self, head: Label, end: Label, body: &[PlStmt]) -> Result<(), PlException> {
        let previous = self.loop_exit.replace(end);
        self.body(body)?;
        self.loop_exit = previous;
        self.machine.jump(head);
        self.machine.bind(end);
        Ok(())
    }

    fn while_loop(&mut self, test: Option<&Expr>, body: &[PlStmt]) -> Result<(), PlException> {
        let index = self.loop_count;
        self.loop_count += 1;
        let head = self.machine.label();
        let end = self.machine.label();
        self.call(move |rt| {
            rt.loops[index].iterations = 0;
            Ok(true)
        });
        self.machine.bind(head);
        if let Some(test) = test {
            self.predicate(test, end)?;
        }
        self.call(move |rt| rt.loops[index].guard().map(|_| true));
        self.loop_body(head, end, body)
    }

    fn for_loop(
        &mut self,
        variable: &str,
        low: &Expr,
        high: &Expr,
        reverse: bool,
        body: &[PlStmt],
    ) -> Result<(), PlException> {
        let index = self.loop_count;
        self.loop_count += 1;
        let head = self.machine.label();
        let end = self.machine.label();
        let low = self.scalar(low)?;
        let high = self.scalar(high)?;
        self.call(move |rt| {
            let low = low.run(rt.executor, rt.env)?;
            let high = high.run(rt.executor, rt.env)?;
            let invalid = || PlException::new("VALUE_ERROR", "FOR loop bound is not numeric");
            let bounds = numeric_value(&low).ok_or_else(invalid)?
                ..=numeric_value(&high).ok_or_else(invalid)?;
            rt.loops[index] = LoopState {
                range: Some(bounds),
                iterations: 0,
            };
            rt.env.push_frame();
            Ok(true)
        });
        self.machine.bind(head);
        let variable = variable.to_owned();
        self.call(move |rt| {
            let state = &mut rt.loops[index];
            let range = state
                .range
                .as_mut()
                .ok_or_else(|| compile_error("missing FOR bounds"))?;
            let next = if reverse {
                range.next_back()
            } else {
                range.next()
            };
            if let Some(value) = next {
                state.guard()?;
                rt.env.declare(&variable, Value::Int(value), false);
                Ok(true)
            } else {
                Ok(false)
            }
        });
        self.machine.if_false(end);
        self.loop_body(head, end, body)?;
        self.call(|rt| {
            rt.env.pop_frame();
            Ok(true)
        });
        Ok(())
    }
}
