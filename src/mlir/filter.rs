//! Borrow operands for simple WHERE conjunctions. UNKNOWN and FALSE both
//! reject a row here. Other expression contexts retain three-valued results.
use crate::sql::{
    self,
    ast::{Expr, Value},
    RowCtx,
};

use crate::jit_cache::{MAX_SHAPES, MAX_SYMBOLS};
use std::{collections::HashMap, ops::Range, sync::Arc};

// A filter key contains resolved slots and branch behavior. Literal numbers
// below are positions in the statement's argument vector, never AST pointers.
#[derive(PartialEq, Eq, Hash)]
enum Test<'a> {
    Compare(&'a str, usize),
    CompareColumn(&'a str, usize),
    Between(usize, bool),
    In(Range<usize>, bool),
    Null(bool),
}

use crate::jit_emitter::{operations, Context, Emitter, MachineCode};
use crate::sql::plsql::PlException;

struct Predicate;
struct Row<'a, 'b> {
    values: &'b [Value],
    arguments: &'b [Value],
    pass: &'a mut bool,
    error: Option<PlException>,
}
impl Context for Predicate {
    type Frame<'a, 'b: 'a> = Row<'a, 'b>;
    #[cfg(test)]
    fn on_invoke() {
        tests::INVOCATIONS.set(tests::INVOCATIONS.get() + 1);
    }
    fn fail<'a, 'b: 'a>(frame: &mut Row<'a, 'b>, error: PlException) {
        frame.error = Some(error);
    }
}
operations!(Predicate, Row);

type Kernel = Arc<MachineCode<Predicate>>;
type Shape<'a> = Vec<(usize, Test<'a>)>;

pub(super) struct Filter {
    code: Kernel,
    arguments: Vec<Value>,
}

#[derive(Default)]
pub(crate) struct FilterTemplates<'a> {
    kernels: HashMap<Shape<'a>, Kernel>,
    pub(crate) reused: usize,
}

#[derive(Default)]
struct Terms<'a> {
    shape: Shape<'a>,
    arguments: Vec<Value>,
}

impl Filter {
    /// With a partial schema, defer unbound comparisons to the complete
    /// residual filter. Reject the entire rewrite for volatile expressions.
    pub fn bind(condition: &Expr, schema: &RowCtx, partial: bool) -> Option<Self> {
        Self::bind_with(condition, schema, partial, None)
    }

    pub(super) fn bind_with<'a>(
        condition: &'a Expr,
        schema: &RowCtx,
        partial: bool,
        cache: Option<&mut FilterTemplates<'a>>,
    ) -> Option<Self> {
        // Keep the native floating point semantics for numeric JIT programs.
        if crate::codegen::codegen_type(condition).is_some() {
            return None;
        }
        let mut tests = Terms::default();
        tests.add(condition, schema, partial)?;
        if tests.shape.is_empty() {
            return None;
        }
        let Terms { shape, arguments } = tests;
        if let Some(cache) = cache.filter(|_| shape.len() <= MAX_SYMBOLS) {
            if let Some(code) = cache.kernels.get(&shape) {
                cache.reused += 1;
                return Some(Self {
                    code: Arc::clone(code),
                    arguments,
                });
            }
            if cache.kernels.len() < MAX_SHAPES {
                let code = Self::compile(&shape)?;
                cache.kernels.insert(shape, Arc::clone(&code));
                return Some(Self { code, arguments });
            }
        }
        Some(Self {
            code: Self::compile(&shape)?,
            arguments,
        })
    }

    fn compile(shape: &Shape<'_>) -> Option<Kernel> {
        let mut emitter = Emitter::<Predicate>::new();
        let done = emitter.label();
        // Terms accepts only pure conjunctions. Reject non-NULL rows
        // before comparisons, keeping the original slots and argument
        // offsets. Emit both passes once, without a per-row dispatch.
        let guards = shape
            .iter()
            .filter(|(_, test)| matches!(test, Test::Null(false)));
        let remaining = shape
            .iter()
            .filter(|(_, test)| !matches!(test, Test::Null(false)));
        for &(index, ref test) in guards.chain(remaining) {
            macro_rules! predicate {
                ($check:expr) => {{
                    let check = $check;
                    emitter.call(done, move |row: &mut Row| {
                        let value = row.values.get(index).unwrap_or(&Value::Null);
                        Ok(check(value, row))
                    });
                    emitter.if_false(done);
                }};
            }
            match *test {
                Test::Null(negated) => {
                    predicate!(move |v: &Value, _: &Row| v.is_null() != negated)
                }
                Test::Compare(op, position) => {
                    let compare = sql::comparison(op)?;
                    predicate!(move |v: &Value, row: &Row| {
                        let other = &row.arguments[position];
                        !v.is_null() && !other.is_null() && compare(sql::cmp_val(v, other))
                    });
                }
                Test::CompareColumn(op, i) => {
                    let compare = sql::comparison(op)?;
                    predicate!(move |v: &Value, row: &Row| !v.is_null()
                        && row.values.get(i).is_some_and(
                            |other| !other.is_null() && compare(sql::cmp_val(v, other))
                        ));
                }
                Test::Between(position, negated) => {
                    predicate!(move |v: &Value, row: &Row| {
                        let low = &row.arguments[position];
                        let high = &row.arguments[position + 1];
                        !v.is_null()
                            && !low.is_null()
                            && !high.is_null()
                            && ((!sql::cmp_val(v, low).is_lt() && !sql::cmp_val(v, high).is_gt())
                                != negated)
                    });
                }
                Test::In(ref positions, negated) => {
                    let positions = positions.clone();
                    predicate!(move |v: &Value, row: &Row| {
                        let values = &row.arguments[positions.clone()];
                        !v.is_null()
                            && if negated {
                                values.iter().all(|other| {
                                    !other.is_null() && !sql::cmp_val(v, other).is_eq()
                                })
                            } else {
                                values
                                    .iter()
                                    .any(|other| !other.is_null() && sql::cmp_val(v, other).is_eq())
                            }
                    });
                }
            }
        }
        emitter.call(done, |row: &mut Row| {
            *row.pass = true;
            Ok(true)
        });
        emitter.bind(done);
        Some(Arc::new(
            emitter.finish().expect("native WHERE publication failed"),
        ))
    }

    pub fn matches(&self, values: &[Value]) -> bool {
        let mut passed = false;
        let mut row = Row {
            values,
            arguments: &self.arguments,
            pass: &mut passed,
            error: None,
        };
        self.code.run(&mut row);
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
                    || crate::sql::column_ref::ColumnRef::parse(name).owner.is_none_or(|owner| {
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
                    Expr::Lit(value) => {
                        let position = self.arguments.len();
                        if col.is_some() {
                            self.arguments.push(value.clone());
                        }
                        Test::Compare(op, position)
                    }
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
                let column = slot(expr)?;
                let position = self.arguments.len();
                if column.is_some() {
                    self.arguments.extend([a.clone(), b.clone()]);
                }
                (column, Test::Between(position, *negated))
            }
            Expr::IsNull { expr, negated } => (slot(expr)?, Test::Null(*negated)),
            Expr::In {
                expr,
                list,
                negated,
            } if list.len() < super::expr::MIN_HASH_LIST => {
                let column = slot(expr)?;
                let start = self.arguments.len();
                for item in list {
                    let Expr::Lit(value) = item else { return None };
                    if column.is_some() {
                        self.arguments.push(value.clone());
                    }
                }
                (column, Test::In(start..self.arguments.len(), *negated))
            }
            _ => return None,
        };
        if let Some(index) = column {
            self.shape.push((index, test));
        }
        Some(())
    }
}

#[cfg(test)]
mod tests;
