//! Read directly from the table, materializing only output cells. Fall back
//! to the general pipeline for window input, HAVING and complex group shapes.
use super::{expr, Op, OpKind};
use crate::sql::{
    self,
    ast::{Expr, Table, Value},
    reduce::{Accumulator, Kind},
    PreparedExpr, RowCtx,
};
use std::collections::HashMap;

pub(super) fn pure(expr: &Expr) -> bool {
    expr::lower(expr).instrs.iter().all(|i| match i {
        expr::Instr::Call { name, .. } => !matches!(
            name.as_str(),
            "NEXTVAL"
                | "CURRVAL"
                | "SYSDATE"
                | "SYSTIMESTAMP"
                | "CURRENT_TIMESTAMP"
                | "CURRENT_DATE"
        ),
        expr::Instr::Opaque(_) => false,
        _ => true,
    })
}

struct Aggregate {
    kind: Kind,
    argument: Option<PreparedExpr>,
    distinct: bool,
}

enum Output {
    First(usize),
    Aggregate(usize),
}

struct Group {
    first: Vec<Value>,
    states: Vec<Accumulator>,
}

pub(super) struct Groups {
    keys: Vec<PreparedExpr>,
    first: Vec<PreparedExpr>,
    aggregates: Vec<Aggregate>,
    outputs: Vec<Output>,
    positions: HashMap<Vec<String>, usize>,
    groups: Vec<Group>,
}

impl Groups {
    pub fn prepare(op: &Op) -> Option<Self> {
        if op.kind != OpKind::GroupBy
            || op.condition.is_some()
            || !op.group_sets.is_empty()
            || !op.group_keys.iter().chain(&op.exprs).all(pure)
        {
            return None;
        }
        let mut first = Vec::new();
        let mut aggregates = Vec::new();
        let mut outputs = Vec::with_capacity(op.exprs.len());
        for e in &op.exprs {
            match e {
                Expr::Call {
                    name,
                    args,
                    distinct,
                } if sql::is_agg(name) => {
                    let star = sql::is_count_star(name, args);
                    let argument = if star {
                        None
                    } else {
                        Some(PreparedExpr::new(args.first()?))
                    };
                    outputs.push(Output::Aggregate(aggregates.len()));
                    aggregates.push(Aggregate {
                        kind: Kind::parse(name)?,
                        argument,
                        distinct: *distinct && !star,
                    });
                }
                Expr::Col(_) | Expr::Lit(_) | Expr::Call { .. } if !sql::has_agg(e) => {
                    outputs.push(Output::First(first.len()));
                    first.push(PreparedExpr::new(e));
                }
                _ => return None,
            }
        }
        Some(Self {
            keys: op.group_keys.iter().map(PreparedExpr::new).collect(),
            first,
            aggregates,
            outputs,
            positions: HashMap::new(),
            groups: Vec::new(),
        })
    }

    fn create(&mut self, row: &RowCtx) -> usize {
        let index = self.groups.len();
        self.groups.push(Group {
            first: self.first.iter_mut().map(|p| p.evaluate(row)).collect(),
            states: self
                .aggregates
                .iter()
                .map(|a| Accumulator::new(a.kind, a.distinct))
                .collect(),
        });
        index
    }

    pub fn push(&mut self, row: &RowCtx) {
        let index = if self.keys.is_empty() {
            if self.groups.is_empty() {
                self.create(row);
            }
            0
        } else {
            let key: Vec<String> = self
                .keys
                .iter_mut()
                .map(|k| k.evaluate(row).to_text())
                .collect();
            if let Some(index) = self.positions.get(&key) {
                *index
            } else {
                let index = self.create(row);
                self.positions.insert(key, index);
                index
            }
        };
        let group = &mut self.groups[index];
        for (state, agg) in group.states.iter_mut().zip(&mut self.aggregates) {
            let value = agg
                .argument
                .as_mut()
                .map_or(Value::Int(1), |arg| arg.evaluate(row));
            state.push(value);
        }
    }

    pub fn finish(mut self, empty: &RowCtx) -> Vec<Vec<Value>> {
        if self.keys.is_empty() && self.groups.is_empty() {
            self.create(empty);
        }
        self.groups
            .into_iter()
            .map(|group| {
                let values: Vec<_> = group.states.into_iter().map(Accumulator::finish).collect();
                self.outputs
                    .iter()
                    .map(|out| match out {
                        Output::First(i) => group.first[*i].clone(),
                        Output::Aggregate(i) => values[*i].clone(),
                    })
                    .collect()
            })
            .collect()
    }
}

pub(super) fn scan(
    table: &Table,
    owners: &[String],
    hits: Option<crate::store::Hits<'_>>,
    condition: Option<&Expr>,
    next: Option<&Op>,
) -> (Vec<Vec<Value>>, Vec<i64>, bool) {
    let count = next.is_some_and(super::counts_all_rows);
    if count && condition.is_none() {
        return (
            vec![vec![Value::Int(table.rows.len() as i64)]],
            vec![1],
            true,
        );
    }
    let schema = RowCtx::new(&table.cols, &[], owners);
    let borrowed = condition.and_then(|e| super::filter::Filter::bind(e, &schema, false));
    let mut predicate = condition
        .filter(|_| borrowed.is_none())
        .map(PreparedExpr::new);
    let mut projection = next
        .filter(|op| op.kind == OpKind::Project && op.exprs.iter().all(pure))
        .map(|op| op.exprs.iter().map(PreparedExpr::new).collect::<Vec<_>>());
    let mut groups = next.and_then(Groups::prepare);
    let mut rows = Vec::new();
    let mut numbers = Vec::new();
    for i in crate::store::positions(table.rows.len(), hits) {
        let row = &table.rows[i];
        let mut ctx = RowCtx::new(&table.cols, row, owners);
        ctx.rownum = i as i64 + 1;
        if borrowed.as_ref().is_some_and(|p| !p.matches(row))
            || predicate.as_mut().is_some_and(|p| !p.matches(&ctx))
        {
            continue;
        }
        if let Some(project) = &mut projection {
            rows.push(project.iter_mut().map(|p| p.evaluate(&ctx)).collect());
        } else if let Some(groups) = &mut groups {
            // The materialized aggregate path evaluates input with no ROWNUM.
            ctx.rownum = 0;
            groups.push(&ctx);
        } else {
            rows.push(row.clone());
            numbers.push(ctx.rownum);
        }
    }
    if let Some(groups) = groups {
        return (
            groups.finish(&RowCtx::new(&table.cols, &[], owners)),
            numbers,
            true,
        );
    }
    (rows, numbers, projection.is_some())
}
