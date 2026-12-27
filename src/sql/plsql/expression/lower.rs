use super::*;
use crate::jit_emitter::{Emitter, Eval, Label};
use expr::Instr;

pub(super) fn compile(ir: &expr::Program) -> Result<Program, PlException> {
    let mut code = Emitter::new();
    let done = code.label();
    let mut compiler = Compiler { code, done };
    compiler.emit(ir, ir.root);
    compiler.code.bind(done);
    compiler.code.finish().map(Program)
}

struct Compiler {
    code: Emitter<Scalar>,
    done: Label,
}

impl Compiler {
    fn step(&mut self, leaf: impl Fn(&mut Frame) -> Eval + Send + Sync + 'static) {
        self.code.call(self.done, leaf);
    }
    fn value(
        &mut self,
        leaf: impl Fn(&mut Frame) -> Result<Value, PlException> + Send + Sync + 'static,
    ) {
        self.step(move |frame| {
            let result = leaf(frame)?;
            frame.stack.push(result);
            Ok(true)
        });
    }

    fn emit(&mut self, ir: &expr::Program, index: usize) {
        match ir.instrs[index].clone() {
            Instr::Const(v) => self.value(move |_| Ok(v.clone())),
            Instr::Col(name) => self.value(move |f| Ok(f.column(&name))),
            Instr::Input(i) => self.value(move |f| Ok(f.inputs[i].clone())),
            Instr::Slot(i) => {
                self.value(move |f| Ok(f.row.vals.get(i).cloned().unwrap_or(Value::Null)))
            }
            Instr::Bind(_) => self.value(|_| Ok(Value::Null)),
            Instr::Un { op, inner } => {
                self.emit(ir, inner);
                self.value(move |f| Ok(eval_un(&op, f.pop())));
            }
            Instr::Bin { op, left, right } => {
                self.emit(ir, left);
                let end = self.code.label();
                if matches!(op.as_str(), "and" | "or") {
                    let decisive = op == "or";
                    self.step(move |f| {
                        Ok(!matches!(f.stack.last(),Some(Value::Bool(v)) if *v==decisive))
                    });
                    self.code.if_false(end);
                }
                self.emit(ir, right);
                self.value(move |f| {
                    let right = f.pop();
                    if f.pl.is_some() && op == "/" && is_zero(&right) {
                        return Err(PlException::new("ZERO_DIVIDE", ""));
                    }
                    Ok(eval_bin(&op, f.pop(), right))
                });
                self.code.bind(end);
            }
            Instr::Call { name, args, .. } => self.call(ir, name, args),
            Instr::GroupCall {
                name,
                args,
                distinct,
            } => {
                self.value(move |f| {
                    if name == "GROUPING" {
                        let present = args.first().is_some_and(|a| {
                            f.active.is_some_and(|keys| {
                                keys.iter().any(|k| format!("{k:?}") == format!("{a:?}"))
                            })
                        });
                        return Ok(Value::Int(i64::from(!present)));
                    }
                    Ok(f.group
                        .map(|rows| {
                            crate::sql::eval_agg(
                                &name,
                                &args,
                                distinct,
                                rows,
                                f.row.cols,
                                f.row.tables,
                            )
                        })
                        .unwrap_or(Value::Null))
                });
            }
            Instr::NumericIn { expr, set, negated } => {
                self.emit(ir, expr);
                self.value(move |f| Ok(set.test(&f.pop(), negated)));
            }
            Instr::In {
                expr,
                list,
                negated,
            } => self.membership(ir, expr, list, negated),
            Instr::IsNull { expr, negated } => {
                self.emit(ir, expr);
                self.value(move |f| Ok(Value::Bool(f.pop().is_null() != negated)));
            }
            Instr::Between {
                expr,
                lo,
                hi,
                negated,
            } => {
                for input in [expr, lo, hi] {
                    self.emit(ir, input);
                }
                self.value(move |f| {
                    let (hi, lo, v) = (f.pop(), f.pop(), f.pop());
                    if v.is_null() || lo.is_null() || hi.is_null() {
                        return Ok(Value::Null);
                    }
                    let inside = !cmp_val(&v, &lo).is_lt() && !cmp_val(&v, &hi).is_gt();
                    Ok(Value::Bool(inside != negated))
                });
            }
            Instr::Like {
                expr,
                pattern,
                escape,
                negated,
            } => {
                self.emit(ir, expr);
                self.emit(ir, pattern);
                if let Some(i) = escape {
                    self.emit(ir, i);
                }
                self.value(move |f| {
                    let esc = escape.and_then(|_| match f.pop() {
                        Value::Text(t) => t.chars().next(),
                        _ => None,
                    });
                    let (p, v) = (f.pop(), f.pop());
                    if p.is_null() || v.is_null() {
                        return Ok(Value::Null);
                    }
                    Ok(Value::Bool(
                        like_match(&p.to_text(), &v.to_text(), esc) != negated,
                    ))
                });
            }
            Instr::DistinctFrom {
                left,
                right,
                negated,
            } => {
                self.emit(ir, left);
                self.emit(ir, right);
                self.value(move |f| {
                    let (r, l) = (f.pop(), f.pop());
                    let distinct = if r.is_null() || l.is_null() {
                        r.is_null() != l.is_null()
                    } else {
                        !cmp_val(&l, &r).is_eq()
                    };
                    Ok(Value::Bool(distinct != negated))
                });
            }
            Instr::Cast { expr, ty } => {
                self.emit(ir, expr);
                self.value(move |f| Ok(cast_value(&f.pop(), &ty)));
            }
            Instr::Case { base, whens, else_ } => self.case(ir, base, whens, else_),
            Instr::QuantifiedValues {
                op,
                left,
                values,
                all,
            } => {
                self.emit(ir, left);
                self.value(move |f| Ok(quantified(f.pop(), &op, values.iter(), all)));
            }
            Instr::Opaque(e) => self.subquery(e),
        }
    }

    fn call(&mut self, ir: &expr::Program, name: String, args: Vec<usize>) {
        if matches!(name.as_str(), "PL_ATTRIBUTE" | "NEXTVAL" | "CURRVAL") {
            let names: Vec<_> = args
                .iter()
                .map(|i| match &ir.instrs[*i] {
                    Instr::Col(c) => Expr::Col(c.clone()),
                    Instr::Const(v) => Expr::Lit(v.clone()),
                    _ => Expr::Lit(Value::Null),
                })
                .collect();
            self.value(move |f| {
                if name == "PL_ATTRIBUTE" {
                    return Ok(f
                        .pl
                        .as_ref()
                        .map(|(executor, _)| executor.eval_attribute(&names))
                        .unwrap_or(Value::Null));
                }
                Ok(eval_call(&name, &names, f.row))
            });
        } else if name == "COALESCE" && !args.is_empty() {
            let end = self.code.label();
            for (n, i) in args.iter().enumerate() {
                self.emit(ir, *i);
                if n + 1 < args.len() {
                    self.step(|f| {
                        if f.stack.last().unwrap().is_null() {
                            f.pop();
                            Ok(true)
                        } else {
                            Ok(false)
                        }
                    });
                    self.code.if_false(end);
                }
            }
            self.code.bind(end);
        } else {
            let count = args.len();
            for i in args {
                self.emit(ir, i);
            }
            self.value(move |f| f.call(&name, count));
        }
    }

    fn case(
        &mut self,
        ir: &expr::Program,
        base: Option<usize>,
        whens: Vec<(usize, usize)>,
        otherwise: Option<usize>,
    ) {
        let end = self.code.label();
        if let Some(i) = base {
            self.emit(ir, i);
        }
        for (test, result) in whens {
            let next = self.code.label();
            self.emit(ir, test);
            self.step(move |f| {
                let test = f.pop();
                if base.is_none() {
                    return Ok(truthy(test));
                }
                let value = f.stack.last().unwrap();
                let hit = !value.is_null() && !test.is_null() && cmp_val(value, &test).is_eq();
                if hit {
                    f.pop();
                }
                Ok(hit)
            });
            self.code.if_false(next);
            self.emit(ir, result);
            self.code.jump(end);
            self.code.bind(next);
        }
        if base.is_some() {
            self.step(|f| {
                f.pop();
                Ok(true)
            });
        }
        if let Some(i) = otherwise {
            self.emit(ir, i);
        } else {
            self.value(|_| Ok(Value::Null));
        }
        self.code.bind(end);
    }

    fn membership(&mut self, ir: &expr::Program, expr: usize, list: Vec<usize>, negated: bool) {
        let done = self.code.label();
        self.emit(ir, expr);
        self.step(|f| Ok(!f.stack.last().unwrap().is_null()));
        self.code.if_false(done);
        self.value(move |_| Ok(Value::Bool(negated)));
        for i in list {
            self.emit(ir, i);
            self.step(move |f| {
                let candidate = f.pop();
                let state = f.pop();
                let value = f.stack.last().unwrap();
                if candidate.is_null() {
                    f.stack.push(Value::Null);
                } else if cmp_val(value, &candidate).is_eq() {
                    f.pop();
                    f.stack.push(Value::Bool(!negated));
                    return Ok(false);
                } else {
                    f.stack.push(state);
                }
                Ok(true)
            });
            self.code.if_false(done);
        }
        self.value(|f| {
            let result = f.pop();
            f.pop();
            Ok(result)
        });
        self.code.bind(done);
    }

    fn subquery(&mut self, e: Expr) {
        match e {
            Expr::Subquery(stmt) => self.value(move |f| {
                let rows = f.query(&stmt)?;
                if rows.len() > 1 {
                    return Err(PlException::new("TOO_MANY_ROWS", ""));
                }
                Ok(rows
                    .into_iter()
                    .next()
                    .and_then(|row| row.into_iter().next())
                    .unwrap_or(Value::Null))
            }),
            Expr::Exists(stmt) => self.value(move |f| Ok(Value::Bool(!f.query(&stmt)?.is_empty()))),
            Expr::InSubquery {
                expr,
                subquery,
                negated,
            } => {
                let ir = expr::lower(&expr);
                self.emit(&ir, ir.root);
                self.value(move |f| {
                    let v = f.pop();
                    if v.is_null() {
                        return Ok(Value::Null);
                    }
                    let rows = f.query(&subquery)?;
                    let mut result = Value::Bool(negated);
                    for item in rows.iter().filter_map(|row| row.first()) {
                        if item.is_null() {
                            result = Value::Null;
                        } else if cmp_val(&v, item).is_eq() {
                            return Ok(Value::Bool(!negated));
                        }
                    }
                    Ok(result)
                });
            }
            Expr::Quantified {
                op,
                left,
                subquery,
                all,
            } => {
                let ir = expr::lower(&left);
                self.emit(&ir, ir.root);
                self.value(move |f| {
                    let v = f.pop();
                    let rows = f.query(&subquery)?;
                    Ok(quantified(
                        v,
                        &op,
                        rows.iter().filter_map(|row| row.first()),
                        all,
                    ))
                });
            }
            _ => self.value(|_| Ok(Value::Null)),
        }
    }
}

fn quantified<'a>(
    left: Value,
    op: &str,
    values: impl Iterator<Item = &'a Value>,
    all: bool,
) -> Value {
    let mut result = Value::Bool(all);
    for candidate in values {
        match eval_bin(op, left.clone(), candidate.clone()) {
            Value::Bool(b) if b != all => return Value::Bool(b),
            Value::Null => result = Value::Null,
            _ => {}
        }
    }
    result
}
