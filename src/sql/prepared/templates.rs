//! Per-table batch compiler cache. The key borrows identifiers from the
//! parsed batch and is discarded before execution. No AST address is
//! retained by either native ABI.
use super::*;
use crate::jit_cache::{MAX_SHAPES, MAX_SYMBOLS};
use std::collections::HashMap;
use std::mem::{discriminant, Discriminant};

// Prefix notation with an explicit arity distinguishes (x+a)*b from
// x+(a*b). Preserve literal type for the numeric and typed result ABIs.
#[derive(PartialEq, Eq, Hash)]
enum Symbol<'a> {
    Column(&'a str),
    Binary(&'a str),
    Unary(&'a str),
    Literal(Discriminant<Value>),
    WideInteger,
}

struct Kernel {
    numeric: Option<Prepared>,
    typed: Arc<Parameterized>,
}

#[derive(Default)]
pub(in crate::sql) struct Templates<'a> {
    kernels: HashMap<Vec<Symbol<'a>>, Kernel>,
    key: Vec<Symbol<'a>>,
    literals: Vec<Value>,
    pub(in crate::sql) reused: usize,
}

impl<'a> Templates<'a> {
    fn collect(&mut self, expr: &'a Expr) -> bool {
        if self.key.len() >= MAX_SYMBOLS {
            return false;
        }
        match expr {
            Expr::Col(name) => self.key.push(Symbol::Column(name)),
            Expr::Lit(value) => {
                // A typed-only literal must never inherit a previous
                // statement's floating frame, in either binding order.
                self.key.push(if value.is_wide_integer() {
                    Symbol::WideInteger
                } else {
                    Symbol::Literal(discriminant(value))
                });
                self.literals.push(value.clone());
            }
            Expr::Bin { op, left, right } => {
                self.key.push(Symbol::Binary(op));
                return self.collect(left) && self.collect(right);
            }
            Expr::Un { op, inner } => {
                self.key.push(Symbol::Unary(op));
                return self.collect(inner);
            }
            _ => return false,
        }
        true
    }

    pub(in crate::sql) fn bind(&mut self, expr: &'a Expr, schema: &RowCtx) -> PreparedExpr {
        self.key.clear();
        self.literals.clear();
        if !self.collect(expr) {
            return PreparedExpr::new(expr);
        }
        let kernel = if let Some(kernel) = self.kernels.get(&self.key) {
            self.reused += 1;
            kernel
        } else {
            if self.kernels.len() >= MAX_SHAPES {
                return PreparedExpr::new(expr);
            }
            let mut numeric = Prepared::new(expr);
            if let Some(kernel) = &mut numeric {
                kernel.bind(schema);
            }
            let mut ir = expr::lower(expr);
            ir.bind(schema);
            // Both emitters visit the leaves of these unary/binary trees
            // left-to-right. Each invocation supplies its own typed values.
            let mut next = 0;
            for instruction in &mut ir.instrs {
                if matches!(instruction, Instr::Const(_)) {
                    *instruction = Instr::Input(next);
                    next += 1;
                }
            }
            assert_eq!(next, self.literals.len());
            let typed = Arc::new(Parameterized {
                ir,
                code: OnceLock::new(),
            });
            self.kernels
                .entry(std::mem::take(&mut self.key))
                .or_insert(Kernel { numeric, typed })
        };
        PreparedExpr {
            native: kernel
                .numeric
                .as_ref()
                .map(|native| native.instantiate(&self.literals)),
            fallback: Fallback::Shared {
                program: Arc::clone(&kernel.typed),
                // Numeric slots are cheap to copy and keep our scratch capacity.
                // Move owned text values directly into the statement instead.
                arguments: if kernel.numeric.is_some() {
                    self.literals.clone()
                } else {
                    std::mem::take(&mut self.literals)
                },
            },
            scratch: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::ast::Column;

    #[test]
    fn text_and_null_kernels_survive_the_binder_and_own_private_inputs() {
        let row = RowCtx::new(&[], &[], &[]);
        let mut plans: Vec<_> = {
            let input = ["a", "한글", "", "'"].map(|text| Expr::Bin {
                op: "||".into(),
                left: Box::new(Expr::Lit(Value::Text(text.into()))),
                right: Box::new(Expr::Lit(Value::Text("!".into()))),
            });
            let null = Expr::Lit(Value::Null);
            let mut cache = Templates::default();
            let mut plans: Vec<_> = input.iter().map(|e| cache.bind(e, &row)).collect();
            plans.push(cache.bind(&null, &row));
            plans.push(cache.bind(&null, &row));
            assert_eq!(cache.reused, 4);
            plans
        };
        for index in [3, 2, 0, 1, 0] {
            let text = plans[index].evaluate(&row).to_text();
            assert_eq!(text, ["a!", "한글!", "!", "'!"][index]);
        }
        assert!(plans[4].evaluate(&row).is_null());
        assert!(plans[5].evaluate(&row).is_null());
    }

    #[test]
    fn cached_numeric_and_typed_sites_use_their_own_inputs() {
        let columns = [Column {
            name: "X".into(),
            ..Default::default()
        }];
        let schema = RowCtx::new(&columns, &[], &[]);
        let equals = |n| Expr::Bin {
            op: "=".into(),
            left: Box::new(Expr::Col("X".into())),
            right: Box::new(Expr::Lit(Value::Int(n))),
        };
        let conditions = [equals(5), equals(11)];
        let mut cache = Templates::default();
        let mut first = cache.bind(&conditions[0], &schema);
        let mut second = cache.bind(&conditions[1], &schema);
        assert_eq!(cache.reused, 1);
        drop(cache);
        for (value, expected) in [
            (Value::Int(5), (true, false)),
            (Value::Text("11".into()), (false, true)),
            (Value::Null, (false, false)),
            (Value::Text("5".into()), (true, false)),
            (Value::Float(11.0), (false, true)),
        ] {
            let values = [value];
            let row = RowCtx::new(&columns, &values, &[]);
            assert_eq!((first.matches(&row), second.matches(&row)), expected);
        }
    }

    #[test]
    fn shape_and_cache_bounds_keep_native_semantics() {
        let row = RowCtx::new(&[], &[], &[]);
        let long = (0..MAX_SYMBOLS).fold(Expr::Lit(Value::Int(7)), |expr, _| Expr::Un {
            op: "-".into(),
            inner: Box::new(expr),
        });
        let names: Vec<_> = (0..=MAX_SHAPES)
            .map(|i| Expr::Col(format!("C{i}")))
            .collect();
        let mut cache = Templates::default();
        assert!(matches!(
            cache.bind(&long, &row).evaluate(&row),
            Value::Int(-7)
        ));
        assert!(cache.kernels.is_empty());
        for expr in &names {
            assert!(cache.bind(expr, &row).evaluate(&row).is_null());
        }
        assert_eq!(cache.kernels.len(), MAX_SHAPES);
        assert!(cache.bind(&names[0], &row).evaluate(&row).is_null());
        assert_eq!(cache.reused, 1);
    }
}
