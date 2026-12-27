//! Borrow operands for simple WHERE conjunctions. UNKNOWN and FALSE both
//! reject a row here. Other expression contexts retain three-valued results.
use crate::sql::{
    self,
    ast::{Expr, Value},
    RowCtx,
};

enum Test<'a> {
    Compare(&'a str, &'a Value),
    CompareColumn(&'a str, usize),
    Between(&'a Value, &'a Value, bool),
    In(Vec<&'a Value>, bool),
    Null(bool),
}

use crate::jit_emitter::{operations, Context, Emitter, MachineCode};
use crate::sql::plsql::PlException;

struct Predicate;
struct Row<'a, 'b> {
    values: &'b [Value],
    pass: &'a mut bool,
    error: Option<PlException>,
}
impl Context for Predicate {
    type Frame<'a, 'b: 'a> = Row<'a, 'b>;
    fn fail<'a, 'b: 'a>(frame: &mut Row<'a, 'b>, error: PlException) {
        frame.error = Some(error);
    }
}
operations!(Predicate, Row);

pub(super) struct Filter(MachineCode<Predicate>);
struct Terms<'a>(Vec<(usize, Test<'a>)>);

impl Filter {
    /// With a partial schema, defer unbound comparisons to the complete
    /// residual filter. Reject the entire rewrite for volatile expressions.
    pub fn bind(condition: &Expr, schema: &RowCtx, partial: bool) -> Option<Self> {
        // Keep the native floating point semantics for numeric JIT programs.
        if crate::codegen::codegen_type(condition).is_some() {
            return None;
        }
        let mut tests = Terms(Vec::new());
        tests.add(condition, schema, partial)?;
        if tests.0.is_empty() {
            return None;
        }
        let mut emitter = Emitter::<Predicate>::new();
        let done = emitter.label();
        for (index, test) in tests.0 {
            macro_rules! predicate {
                ($check:expr) => {{
                    let check = $check;
                    emitter.call(done, move |row: &mut Row| {
                        let value = row.values.get(index).unwrap_or(&Value::Null);
                        Ok(check(value, row.values))
                    });
                    emitter.if_false(done);
                }};
            }
            match test {
                Test::Null(negated) => {
                    predicate!(move |v: &Value, _: &[Value]| v.is_null() != negated)
                }
                Test::Compare(op, other) => {
                    let compare = sql::comparison(op)?;
                    let other = other.clone();
                    predicate!(move |v: &Value, _: &[Value]| !v.is_null()
                        && !other.is_null()
                        && compare(sql::cmp_val(v, &other)));
                }
                Test::CompareColumn(op, i) => {
                    let compare = sql::comparison(op)?;
                    predicate!(move |v: &Value, values: &[Value]| !v.is_null()
                        && values.get(i).is_some_and(
                            |other| !other.is_null() && compare(sql::cmp_val(v, other))
                        ));
                }
                Test::Between(low, high, negated) => {
                    let (low, high) = (low.clone(), high.clone());
                    predicate!(move |v: &Value, _: &[Value]| !v.is_null()
                        && !low.is_null()
                        && !high.is_null()
                        && ((!sql::cmp_val(v, &low).is_lt() && !sql::cmp_val(v, &high).is_gt())
                            != negated));
                }
                Test::In(values, negated) => {
                    let values: Vec<_> = values.into_iter().cloned().collect();
                    predicate!(move |v: &Value, _: &[Value]| !v.is_null()
                        && if negated {
                            values
                                .iter()
                                .all(|other| !other.is_null() && !sql::cmp_val(v, other).is_eq())
                        } else {
                            values
                                .iter()
                                .any(|other| !other.is_null() && sql::cmp_val(v, other).is_eq())
                        });
                }
            }
        }
        emitter.call(done, |row: &mut Row| {
            *row.pass = true;
            Ok(true)
        });
        emitter.bind(done);
        Some(Self(
            emitter.finish().expect("native WHERE publication failed"),
        ))
    }

    pub fn matches(&self, values: &[Value]) -> bool {
        let mut passed = false;
        let mut row = Row {
            values,
            pass: &mut passed,
            error: None,
        };
        self.0.run(&mut row);
        if let Some(e) = row.error {
            panic!("{}", e.to_ora_string())
        }
        passed
    }
}

impl<'a> Terms<'a> {
    fn add(&mut self, condition: &'a Expr, schema: &RowCtx, partial: bool) -> Option<()> {
        let slot = |expr: &Expr| {
            let Expr::Col(name) = expr else { return None };
            if name.eq_ignore_ascii_case("ROWNUM") {
                return None;
            }
            let position = schema.slot(name).filter(|&i| {
                // The normal lookup falls back to a bare column. An owner
                // absent from a partial schema may still appear to the right.
                !partial
                    || name.rsplit_once('.').is_none_or(|(owner, _)| {
                        schema
                            .tables
                            .get(i)
                            .is_some_and(|t| t.eq_ignore_ascii_case(owner))
                    })
            });
            if position.is_none() && !partial {
                None
            } else {
                Some(position)
            }
        };
        let (column, test) = match condition {
            Expr::Bin { op, left, right } if op == "and" => {
                self.add(left, schema, partial)?;
                return self.add(right, schema, partial);
            }
            Expr::Bin { op, left, right } if sql::comparison(op).is_some() => {
                let col = slot(left)?;
                let test = match &**right {
                    Expr::Lit(value) => Test::Compare(op, value),
                    expr => match slot(expr)? {
                        Some(other) => Test::CompareColumn(op, other),
                        None => return Some(()),
                    },
                };
                (col, test)
            }
            Expr::Between {
                expr,
                lo,
                hi,
                negated,
            } => {
                let (Expr::Lit(a), Expr::Lit(b)) = (&**lo, &**hi) else {
                    return None;
                };
                (slot(expr)?, Test::Between(a, b, *negated))
            }
            Expr::IsNull { expr, negated } => (slot(expr)?, Test::Null(*negated)),
            Expr::In {
                expr,
                list,
                negated,
            } if list.len() < super::expr::MIN_HASH_LIST => {
                let literals = list
                    .iter()
                    .map(|e| if let Expr::Lit(v) = e { Some(v) } else { None })
                    .collect::<Option<Vec<_>>>()?;
                (slot(expr)?, Test::In(literals, *negated))
            }
            _ => return None,
        };
        if let Some(index) = column {
            self.0.push((index, test));
        }
        Some(())
    }
}
