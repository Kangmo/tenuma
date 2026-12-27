//! Bind analytic values as additional inputs to a prepared expression.
//! Per-row execution never rebuilds the expression from syntax nodes.
use super::*;
use sqlmod::{PreparedExpr, RowCtx};

pub(super) fn window_projection(
    proj: &[Expr],
    rows: &[Vec<Value>],
    cols: &[Column],
    tabs: &[String],
) -> Vec<Vec<Value>> {
    let mut slots = std::collections::HashMap::new();
    let mut columns = Vec::new();
    let mut programs: Vec<_> = proj.iter().map(PreparedExpr::new).collect();
    for program in &mut programs {
        program.inputs(|expr| {
            if !matches!(expr, Expr::Window { .. }) {
                return None;
            }
            let key = bincode::serialize(expr).expect("window signature");
            Some(*slots.entry(key).or_insert_with(|| {
                columns.push(eval_window(expr, rows, cols, tabs));
                columns.len() - 1
            }))
        });
    }
    let mut inputs = Vec::with_capacity(columns.len());
    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            let mut ctx = RowCtx::new(cols, row, tabs);
            ctx.rownum = index as i64 + 1;
            inputs.clear();
            inputs.extend(
                columns
                    .iter_mut()
                    .map(|values| std::mem::replace(&mut values[index], Value::Null)),
            );
            programs
                .iter_mut()
                .map(|p| p.with_inputs(&ctx, &inputs))
                .collect()
        })
        .collect()
}

struct Parent {
    index: usize,
    next_child: usize,
    values: Vec<Value>,
}

/// Depth-first, retaining only row indices and compiled PRIOR operands on
/// the path. A cycle is skipped with NOCYCLE and rejected otherwise.
pub(super) fn hierarchical_rows(
    rows: &[Vec<Value>],
    cols: &[Column],
    tabs: &[String],
    cond: &Expr,
    start: Option<&Expr>,
    nocycle: bool,
) -> Result<Vec<(Vec<Value>, Vec<Value>, i64)>, String> {
    let mut output = Vec::new();
    let mut start = start.map(PreparedExpr::new);
    let mut predicate = PreparedExpr::new(cond);
    let mut prior = Vec::new();
    predicate.inputs(|expr| {
        let Expr::Prior(inner) = expr else {
            return None;
        };
        prior.push(PreparedExpr::new(inner));
        Some(prior.len() - 1)
    });
    let ctx = |index: usize| RowCtx::new(cols, &rows[index], tabs);
    let mut parent = |index| Parent {
        index,
        next_child: 0,
        values: prior.iter_mut().map(|p| p.evaluate(&ctx(index))).collect(),
    };
    for (root, row) in rows.iter().enumerate() {
        if start.as_mut().is_some_and(|p| !p.matches(&ctx(root))) {
            continue;
        }
        output.push((row.clone(), row.clone(), 1));
        let mut path = vec![parent(root)];
        while let Some(top) = path.last_mut() {
            if top.next_child >= rows.len() {
                path.pop();
                continue;
            }
            let child = top.next_child;
            top.next_child += 1;
            if !sqlmod::truthy(predicate.with_inputs(&ctx(child), &top.values)) {
                continue;
            }
            if path.iter().any(|p| p.index == child) {
                if nocycle {
                    continue;
                }
                return Err("ORA-01436: CONNECT BY loop in user data".into());
            }
            output.push((rows[child].clone(), row.clone(), path.len() as i64 + 1));
            path.push(parent(child));
        }
    }
    Ok(output)
}
