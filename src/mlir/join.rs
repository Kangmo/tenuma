//! Build on the right and probe in left input order. Each bucket keeps the
//! original right row indices so duplicates and outer joins retain their order.
use crate::sql::ast::{Column, Expr, Value};
use std::collections::HashMap;

/// A qualified equality in a conjunction is a necessary condition. Keep the
/// original ON predicate as a residual check, including all other conjuncts.
pub(super) fn equality(
    expr: &Expr,
    columns: &[Column],
    owners: &[String],
    left_width: usize,
) -> Option<(usize, usize)> {
    let Expr::Bin { op, left, right } = expr else {
        return None;
    };
    if op == "and" {
        return equality(left, columns, owners, left_width)
            .or_else(|| equality(right, columns, owners, left_width));
    }
    if op != "=" {
        return None;
    }
    let resolve = |e: &Expr| {
        let Expr::Col(name) = e else { return None };
        let column = crate::sql::column_ref::ColumnRef::parse(name);
        let owner = column.owner?;
        columns
            .iter()
            .zip(owners)
            .position(|(c, t)| t.eq_ignore_ascii_case(owner) && column.matches(&c.name))
    };
    let (a, b) = (resolve(left)?, resolve(right)?);
    (a.min(b) < left_width && a.max(b) >= left_width).then(|| (a.min(b), a.max(b) - left_width))
}

#[derive(Eq, Hash, PartialEq)]
enum Key<'a> {
    Number(u64),
    Text(&'a str),
}

fn key(value: &Value) -> Option<Key<'_>> {
    // Numeric equality permits int/float comparisons and both signs of zero.
    // Large integers sharing an f64 bucket are rechecked by the caller.
    match value {
        Value::Int(_) | Value::Float(_) => value.numeric_key().map(Key::Number),
        Value::Text(s) => Some(Key::Text(s)),
        _ => None,
    }
}

pub(super) struct Index<'a> {
    buckets: HashMap<Key<'a>, Vec<usize>>,
    left_column: usize,
}

impl<'a> Index<'a> {
    pub(super) fn build(
        left: &[Vec<Value>],
        right: &'a [Vec<Value>],
        (a, b): (usize, usize),
    ) -> Option<Self> {
        // Mixed text/numeric values, booleans and non-finite numbers need the
        // evaluator's coercions. Declared column types alone are insufficient.
        let mut text = None;
        let mut buckets = HashMap::<_, Vec<_>>::with_capacity(right.len());
        for (i, row) in right.iter().enumerate() {
            let value = row.get(b)?;
            if value.is_null() {
                continue;
            }
            let k = key(value)?;
            let is_text = matches!(k, Key::Text(_));
            if text
                .replace(is_text)
                .is_some_and(|previous| previous != is_text)
            {
                return None;
            }
            buckets.entry(k).or_default().push(i);
        }
        for row in left {
            let value = row.get(a)?;
            if value.is_null() {
                continue;
            }
            if text.is_some_and(|expected| expected != matches!(value, Value::Text(_))) {
                return None;
            }
            key(value)?;
        }
        Some(Self {
            buckets,
            left_column: a,
        })
    }

    pub(super) fn matches<'b>(&'b self, row: &'b [Value]) -> &'b [usize] {
        key(&row[self.left_column])
            .and_then(|k| self.buckets.get(&k))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_skips_nulls_and_preserves_matching_positions() {
        let left = vec![vec![Value::Int(0)], vec![Value::Null]];
        let right = vec![
            vec![Value::Float(-0.0)],
            vec![Value::Null],
            vec![Value::Int(0)],
        ];
        let index = Index::build(&left, &right, (0, 0)).unwrap();
        assert_eq!(index.matches(&left[0]), &[0, 2]);
        assert!(index.matches(&left[1]).is_empty());
        let text = vec![vec![Value::Text("0".into())]];
        assert!(Index::build(&text, &right, (0, 0)).is_none());
        assert_eq!(
            Index::build(&text, &text, (0, 0))
                .unwrap()
                .matches(&text[0]),
            &[0]
        );
        assert!(Index::build(&left, &[vec![Value::Float(f64::NAN)]], (0, 0)).is_none());
    }
}

/// Columns required by a chain of USING joins, including columns that only
/// feed later joins or filters. Opaque expressions require the full schema.
pub(super) fn required<'a>(
    joins: &[crate::sql::ast::JoinSpec],
    expressions: impl Iterator<Item = &'a Expr>,
) -> Option<std::collections::HashSet<String>> {
    use super::expr::{lower, Instr};
    let mut names = std::collections::HashSet::new();
    for join in joins {
        if join.on_expr.is_some() || join.lhs_col.is_empty() || join.kind.starts_with("NATURAL") {
            return None;
        }
        names.insert(join.lhs_col.to_ascii_uppercase());
        names.insert(join.rhs_col.to_ascii_uppercase());
    }
    for expr in expressions {
        for instr in lower(expr).instrs {
            match instr {
                Instr::Col(name) => {
                    let column = crate::sql::column_ref::ColumnRef::parse(&name);
                    names.insert(column.name.to_ascii_uppercase());
                }
                Instr::Opaque(_) => return None,
                _ => {}
            }
        }
    }
    Some(names)
}

pub(super) fn columns(
    cols: &[Column],
    required: Option<&std::collections::HashSet<String>>,
) -> Vec<usize> {
    cols.iter()
        .enumerate()
        .filter_map(|(index, col)| {
            required
                .is_none_or(|names| names.contains(&col.name.to_ascii_uppercase()))
                .then_some(index)
        })
        .collect()
}
