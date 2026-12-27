//! Resolve names before projection. Direct plans sort source positions.
//! Materialized pipelines keep any extra keys only through the fetch stage.
use super::{execute_ops, new_op, Column, Expr, Op, OpKind, Store, Value};
use crate::sql::{column_ref::ColumnRef, RowCtx};

pub(super) type Key = (usize, bool, bool);

pub(super) enum Slot {
    Output(usize),
    Source(usize),
}

pub(super) fn resolve<'a>(
    order: &[(String, bool, bool)],
    labels: &[String],
    columns: &[Column],
    owners: impl Iterator<Item = &'a str> + Clone,
    mut bind: impl FnMut(Slot, &str) -> Result<usize, String>,
) -> Result<Vec<Key>, String> {
    let mut keys = Vec::with_capacity(order.len());
    for (name, ascending, nulls_first) in order {
        let invalid = || format!("ORA-00904: invalid identifier: {name}");
        let slot =
            if let Ok(ordinal) = name.parse::<usize>() {
                let index = ordinal
                    .checked_sub(1)
                    .filter(|&n| n < labels.len())
                    .ok_or_else(invalid)?;
                Slot::Output(index)
            } else {
                let key = ColumnRef::parse(name);
                let label = labels
                    .iter()
                    .position(|label| key.owner.is_none() && key.matches(label));
                if let Some(index) = label {
                    Slot::Output(index)
                } else {
                    let mut matches = columns.iter().zip(owners.clone()).enumerate().filter(
                        |(_, (col, owner))| {
                            key.matches(&col.name)
                                && key
                                    .owner
                                    .is_none_or(|want| want.eq_ignore_ascii_case(owner))
                        },
                    );
                    let (index, _) = matches.next().ok_or_else(invalid)?;
                    if matches.next().is_some() {
                        return Err(format!("ORA-00918: column ambiguously defined: {name}"));
                    }
                    Slot::Source(index)
                }
            };
        keys.push((bind(slot, name)?, *ascending, *nulls_first));
    }
    Ok(keys)
}

pub(super) fn outputs(
    order: &[(String, bool, bool)],
    labels: &[String],
) -> Result<Vec<Key>, String> {
    resolve(
        order,
        labels,
        &[],
        std::iter::empty(),
        |slot, _| match slot {
            Slot::Output(index) => Ok(index),
            Slot::Source(_) => unreachable!("no input schema for set results"),
        },
    )
}

pub(super) struct Materialized {
    keys: Vec<Key>,
    visible: usize,
    hidden: bool,
}

impl Materialized {
    pub fn bind<'a>(
        order: &[(String, bool, bool)],
        labels: &[String],
        projection: &mut Vec<Expr>,
        schema: &RowCtx,
        distinct: bool,
        groups: Option<impl Iterator<Item = &'a Expr> + Clone>,
    ) -> Result<Self, String> {
        let keys = resolve(
            order,
            labels,
            schema.cols,
            schema.tables.iter().map(String::as_str),
            |slot, name| {
                let source = match slot {
                    Slot::Output(index) => return Ok(index),
                    Slot::Source(index) => index,
                };
                let same = |expr: &Expr| matches!(expr, Expr::Col(column) if schema.slot(column) == Some(source));
                if let Some(index) = projection.iter().position(same) {
                    return Ok(index);
                }
                if distinct {
                    return Err("ORA-01791: not a SELECTed expression".into());
                }
                let expr = match &groups {
                    Some(group) => group
                        .clone()
                        .find(|expr| same(expr))
                        .cloned()
                        .ok_or("ORA-00979: not a GROUP BY expression")?,
                    None => Expr::Col(name.to_owned()),
                };
                projection.push(expr);
                Ok(projection.len() - 1)
            },
        )?;
        Ok(Self {
            keys,
            visible: labels.len(),
            hidden: projection.len() > labels.len(),
        })
    }

    pub fn execute(
        self,
        store: &mut Store,
        ops: &mut Vec<Op>,
        limit: Option<i64>,
        offset: Option<i64>,
        with_ties: bool,
        percent: bool,
    ) -> Vec<Vec<Value>> {
        let tie_keys = with_ties.then(|| self.keys.clone());
        if !self.keys.is_empty() {
            let mut sort = new_op(OpKind::Sort);
            sort.order = self.keys;
            ops.push(sort);
        }
        if limit.is_some() || offset.is_some() {
            let mut fetch = new_op(OpKind::Fetch);
            fetch.fetch_percent = percent;
            fetch.fetch = Some((limit.unwrap_or(i64::MAX), offset.unwrap_or(0), with_ties));
            fetch.order = tie_keys.unwrap_or_default();
            ops.push(fetch);
        }
        let mut rows = execute_ops(store, ops).rows;
        if self.hidden {
            for row in &mut rows {
                row.truncate(self.visible);
            }
        }
        rows
    }
}

// Preserve the public helper's treatment of unknown columns. The SQL
// compiler instead rejects an invalid compound key before sorting.
pub(crate) fn sort_materialized(
    labels: &[String],
    rows: &mut Vec<Vec<Value>>,
    order: &[(String, bool, bool)],
    limit: Option<i64>,
) {
    let keys: Vec<_> = order
        .iter()
        .filter_map(|key| outputs(std::slice::from_ref(key), labels).ok()?.pop())
        .collect();
    super::pipeline::sort_result(rows, &keys);
    if let Some(n) = limit {
        super::pipeline::fetch_rows(rows, &keys, n, 0, false, false);
    }
}
