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

pub(super) struct Filter<'a>(Vec<(usize, Test<'a>)>);

impl<'a> Filter<'a> {
    /// With a partial schema, defer unbound comparisons to the complete
    /// residual filter. Reject the entire rewrite for volatile expressions.
    pub fn bind(condition: &'a Expr, schema: &RowCtx, partial: bool) -> Option<Self> {
        // Keep the native floating point semantics for numeric JIT programs.
        if crate::codegen::codegen_type(condition).is_some() {
            return None;
        }
        let mut tests = Self(Vec::new());
        tests.add(condition, schema, partial)?;
        (!tests.0.is_empty()).then_some(tests)
    }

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

    pub fn matches(&self, row: &[Value]) -> bool {
        let get = |i: usize| row.get(i).unwrap_or(&Value::Null);
        self.0.iter().all(|(index, test)| {
            let value = get(*index);
            let compare = |op: &str, other: &Value| {
                !other.is_null()
                    && sql::comparison(op).is_some_and(|test| test(sql::cmp_val(value, other)))
            };
            match test {
                Test::Null(negated) => value.is_null() != *negated,
                _ if value.is_null() => false,
                Test::Compare(op, other) => compare(op, other),
                Test::CompareColumn(op, i) => compare(op, get(*i)),
                Test::Between(lo, hi, negated) => {
                    !lo.is_null()
                        && !hi.is_null()
                        && ((compare(">=", lo) && compare("<=", hi)) != *negated)
                }
                Test::In(values, false) => values.iter().any(|v| compare("=", v)),
                Test::In(values, true) => values.iter().all(|v| compare("<>", v)),
            }
        })
    }
}
