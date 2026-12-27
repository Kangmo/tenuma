//! Per-site data for a shared scalar. A two-column point predicate
//! needs two typed constants and four numbers (two variables plus
//! their constants). Keep longer expressions on the dynamic path.
use super::{Prepared, Value};

const INLINE_LITERALS: usize = 2;
const INLINE_NUMBERS: usize = 4;

pub(super) enum Arguments {
    Inline {
        values: [Value; INLINE_LITERALS],
        count: usize,
        frame: [f64; INLINE_NUMBERS],
    },
    Dynamic {
        values: Vec<Value>,
        frame: Vec<f64>,
    },
}

impl Arguments {
    pub(super) fn bind(literals: &mut Vec<Value>, numeric: Option<&Prepared>) -> Self {
        let count = literals.len();
        let width = numeric.map_or(0, Prepared::frame_len);
        let mut arguments = if count <= INLINE_LITERALS && width <= INLINE_NUMBERS {
            let mut values = [const { Value::Null }; INLINE_LITERALS];
            for (slot, value) in values.iter_mut().zip(literals.drain(..)) {
                *slot = value;
            }
            Self::Inline {
                values,
                count,
                frame: [0.0; INLINE_NUMBERS],
            }
        } else {
            Self::Dynamic {
                values: std::mem::take(literals),
                frame: vec![0.0; width],
            }
        };
        if let Some(kernel) = numeric {
            let (values, frame) = arguments.parts();
            kernel.bind_constants(values, frame);
        }
        arguments
    }

    pub(super) fn parts(&mut self) -> (&[Value], &mut [f64]) {
        match self {
            Self::Inline {
                values,
                count,
                frame,
            } => (&values[..*count], frame),
            Self::Dynamic { values, frame } => (values, frame),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::{Expr, RowCtx};

    #[test]
    fn literal_storage_moves_values_and_hides_unused_capacity() {
        for count in 0..=INLINE_LITERALS + 1 {
            let mut literals = vec![Value::Text("한글".into()); count];
            let mut args = Arguments::bind(&mut literals, None);
            assert!(literals.is_empty());
            assert_eq!(
                matches!(args, Arguments::Inline { .. }),
                count <= INLINE_LITERALS
            );
            let (values, _) = args.parts();
            assert_eq!(values.len(), count);
            assert!(values
                .iter()
                .all(|v| matches!(v, Value::Text(s) if s == "한글")));
        }
    }

    #[test]
    #[should_panic(expected = "range end index")]
    fn undersized_native_input_is_rejected_before_the_call() {
        let numeric = Prepared::new(&Expr::Lit(Value::Int(7))).unwrap();
        numeric.run_bound(&RowCtx::new(&[], &[], &[]), &mut []);
    }
}
