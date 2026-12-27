//! One accumulator per group and output. Both the resident scan and the
//! materialized aggregate evaluator use the same NULL and numeric rules.
use super::{ast::Value, cmp_val};
use std::collections::HashSet;

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Count,
    Sum,
    Avg,
    Min,
    Max,
}

impl Kind {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "COUNT" => Self::Count,
            "SUM" => Self::Sum,
            "AVG" => Self::Avg,
            "MIN" => Self::Min,
            "MAX" => Self::Max,
            _ => return None,
        })
    }
}

pub(crate) struct Accumulator {
    kind: Kind,
    seen: Option<HashSet<String>>,
    count: i64,
    integer: i128,
    float: Option<f64>,
    best: Value,
}

impl Accumulator {
    pub fn new(kind: Kind, distinct: bool) -> Self {
        Self {
            kind,
            seen: distinct.then(HashSet::new),
            count: 0,
            integer: 0,
            float: None,
            best: Value::Null,
        }
    }

    pub fn push(&mut self, value: Value) {
        if value.is_null()
            || self
                .seen
                .as_mut()
                .is_some_and(|s| !s.insert(value.to_text()))
        {
            return;
        }
        self.count += 1;
        match self.kind {
            Kind::Count => {}
            Kind::Sum | Kind::Avg => match value {
                Value::Int(n) => self.integer += i128::from(n),
                Value::Float(x) => *self.float.get_or_insert(0.0) += x,
                _ => {}
            },
            Kind::Min | Kind::Max => {
                if self.best.is_null()
                    || match self.kind {
                        Kind::Min => cmp_val(&value, &self.best).is_lt(),
                        _ => cmp_val(&value, &self.best).is_gt(),
                    }
                {
                    self.best = value;
                }
            }
        }
    }

    pub fn finish(self) -> Value {
        match self.kind {
            Kind::Count => Value::Int(self.count),
            _ if self.count == 0 => Value::Null,
            Kind::Sum if self.float.is_none() => i64::try_from(self.integer)
                .map(Value::Int)
                .unwrap_or_else(|_| Value::Float(self.integer as f64)),
            Kind::Sum | Kind::Avg => {
                let total = self.float.unwrap_or_default() + self.integer as f64;
                if matches!(self.kind, Kind::Avg) {
                    Value::Float(total / self.count as f64)
                } else {
                    Value::Float(total)
                }
            }
            Kind::Min | Kind::Max => self.best,
        }
    }
}
