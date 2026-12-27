// mlir.rs — a from-scratch MLIR-style execution IR for the SQL engine.
// Ops are dataflow stages (Scan -> Filter -> Project/GroupBy -> Distinct ->
// Sort -> Limit) that run over the from-scratch store; the executor is
// hand-written Rust (no MLIR runtime dependency) but mirrors the MLIR
// dialect-and-executor model: SQL is lowered to ops, optimized implicitly,
// and executed over typed Value rows.
//
// M10 additions: join-kind-aware base rows (INNER/LEFT/RIGHT/FULL/CROSS with
// NULL-extension), GROUP BY / HAVING as a GroupBy op (aggregates folded per
// group via sql::eval_group_expr), DISTINCT, multi-key ORDER BY resolved
// against output columns (name or 1-based position), and recursive compound
// queries (UNION / INTERSECT / MINUS / EXCEPT, with ALL multiset semantics).

pub mod expr;
mod join;
mod resident;
mod filter;

use crate::sql as sqlmod;
use crate::sql::ast::{Column, ColTy, Expr, JoinSpec, Statement, Table, TableConstraints, Value};
use crate::store::Store;

#[derive(Debug, Clone, PartialEq)]
pub enum OpKind { Scan, Filter, Project, GroupBy, Distinct, Sort, Limit, Fetch, Seed, Const }

#[derive(Debug, Clone)]
pub struct Op {
    pub kind: OpKind,
    pub table: String,
    pub cols: Vec<String>,
    pub condition: Option<Expr>,
    pub exprs: Vec<Expr>,
    pub group_keys: Vec<Expr>,
    pub rows: Vec<Vec<Value>>,
    pub order: Vec<(usize, bool, bool)>,
    pub col_defs: Vec<Column>,
    /// Owning table per column of `col_defs` (parallel vec; empty = unqualified).
    pub tables: Vec<String>,
    /// Fetch (OFFSET/FETCH FIRST/LIMIT): (limit, offset, with_ties).
    pub fetch: Option<(i64, i64, bool)>,
    /// `FETCH FIRST n PERCENT`: interpret fetch.0 as a percentage.
    pub fetch_percent: bool,
    /// Expanded GROUPING SETS / ROLLUP / CUBE key lists (empty = group_keys).
    pub group_sets: Vec<Vec<Expr>>,
}

fn new_op(kind: OpKind) -> Op {
    Op { kind, table: String::new(), cols: vec![], condition: None, exprs: vec![], group_keys: vec![], rows: vec![], order: vec![], col_defs: vec![], tables: vec![], fetch: None, fetch_percent: false, group_sets: vec![] }
}

pub struct RunResult { pub rows: Vec<Vec<Value>> }

fn counts_all_rows(op: &Op) -> bool {
    op.kind == OpKind::GroupBy && op.condition.is_none()
        && op.group_keys.is_empty() && op.group_sets.is_empty()
        && matches!(op.exprs.as_slice(), [Expr::Call {name, args, distinct: false}]
            if sqlmod::is_count_star(name, args))
}

pub fn execute_ops(store: &mut Store, ops: &mut Vec<Op>) -> RunResult {
    let mut current: Vec<Vec<Value>> = Vec::new();
    let mut col_defs: Vec<Column> = Vec::new();
    let mut tables: Vec<String> = Vec::new();
    /// ROWNUM per current row (scan position, 1-based, before WHERE).
    let mut rownums: Vec<i64> = Vec::new();
    let mut pipeline = ops.drain(..).peekable();
    while let Some(op) = pipeline.next() {
        match op.kind {
            OpKind::Seed => {
                current = op.rows;
                col_defs = op.col_defs;
                tables = op.tables;
                rownums = (1..=current.len() as i64).collect();
            }
            OpKind::Scan => {
                if !op.rows.is_empty() {
                    // Base rows precomputed by build_base (scan + joins).
                    current = op.rows;
                    col_defs = op.col_defs;
                    tables = op.tables;
                } else if op.table.eq_ignore_ascii_case("DUAL") {
                    current = vec![vec![Value::Text("X".into())]];
                    col_defs = vec![Column { name: "DUMMY".into(), ty: ColTy::Text, len: 1, ..Default::default() }];
                    tables = vec!["DUAL".into()];
                } else {
                    let filter = pipeline.next_if(|op| op.kind == OpKind::Filter);
                    let condition = filter.as_ref().and_then(|f| f.condition.as_ref());
                    let hits = store.candidates(&op.table, condition);
                    if let Some(table) = store.db.table(&op.table) {
                        col_defs = table.cols.clone();
                        tables = vec![op.table; table.cols.len()];
                        let consumed;
                        (current, rownums, consumed) = resident::scan(
                            table, &tables, hits.as_deref(), condition, pipeline.peek(),
                        );
                        if consumed { pipeline.next(); }
                        continue;
                    }
                    current.clear();
                }
                rownums = (1..=current.len() as i64).collect();
            }
            OpKind::Const => {
                if let Some(e) = op.exprs.first() {
                    let ctx = sqlmod::RowCtx::new(&[], &[], &[]);
                    let v = sqlmod::eval(e, &ctx);
                    current = vec![vec![Value::Text(op.table.clone()), v]];
                }
            }
            OpKind::Filter => {
                let mut kept = Vec::new();
                let mut kept_rownums = Vec::new();
                let mut predicate = op.condition.as_ref().map(sqlmod::PreparedExpr::new);
                for (idx, r) in current.into_iter().enumerate() {
                    let mut ctx = sqlmod::RowCtx::new(&col_defs, &r, &tables);
                    ctx.rownum = idx as i64 + 1;
                    if predicate.as_mut().is_none_or(|p| p.matches(&ctx)) {
                        kept.push(r);
                        kept_rownums.push(idx as i64 + 1);
                    }
                }
                current = kept;
                rownums = kept_rownums;
            }
            OpKind::Project => {
                current = current.iter().enumerate().map(|(idx, r)| {
                    let mut ctx = sqlmod::RowCtx::new(&col_defs, r, &tables);
                    ctx.rownum = rownums.get(idx).copied().unwrap_or(idx as i64 + 1);
                    op.exprs.iter().map(|e| sqlmod::eval(e, &ctx)).collect()
                }).collect();
            }
            OpKind::GroupBy => {
                if let Some(mut groups) = resident::Groups::prepare(&op) {
                    for row in &current {
                        groups.push(&sqlmod::RowCtx::new(&col_defs, row, &tables));
                    }
                    current = groups.finish(&sqlmod::RowCtx::new(&col_defs, &[], &tables));
                    col_defs.clear();
                    tables.clear();
                    continue;
                }
                if !op.group_sets.is_empty() {
                    // One pass per grouping set; columns outside the active
                    // set evaluate to NULL and GROUPING() reports 1 for them.
                    let mut out = Vec::new();
                    for active_set in &op.group_sets {
                        let mut groups: Vec<Vec<Vec<Value>>> = Vec::new();
                        let mut seen_keys: Vec<Vec<Value>> = Vec::new();
                        for r in &current {
                            let key: Vec<Value> = active_set.iter()
                                .map(|k| sqlmod::eval(k, &sqlmod::RowCtx::new(&col_defs, r, &tables)))
                                .collect();
                            match seen_keys.iter().position(|gk| gk.len() == key.len() && gk.iter().zip(key.iter()).all(|(a, b)| a.to_text() == b.to_text())) {
                                Some(pi) => groups[pi].push(r.clone()),
                                None => { seen_keys.push(key); groups.push(vec![r.clone()]); }
                            }
                        }
                        if active_set.is_empty() && groups.is_empty() { groups.push(Vec::new()); }
                        for grows in &groups {
                            if let Some(h) = &op.condition {
                                if !sqlmod::truthy_group_expr_masked(h, grows, &col_defs, &tables, active_set) { continue; }
                            }
                            out.push(op.exprs.iter()
                                .map(|e| sqlmod::eval_group_expr_masked(e, grows, &col_defs, &tables, active_set))
                                .collect());
                        }
                    }
                    current = out;
                    col_defs = vec![];
                    tables = vec![];
                    continue;
                }
                // Hash group positions, not output order. Keep the original
                // text-based equivalence and move the rows into their groups.
                let mut groups: Vec<Vec<Vec<Value>>> = Vec::new();
                if op.group_keys.is_empty() {
                    // A bare aggregate always has one group, even on no input.
                    groups.push(current);
                } else {
                    let mut positions = std::collections::HashMap::new();
                    for row in current {
                        let ctx = sqlmod::RowCtx::new(&col_defs, &row, &tables);
                        let key: Vec<_> = op.group_keys.iter()
                            .map(|k| sqlmod::eval(k, &ctx).to_text()).collect();
                        let index = *positions.entry(key).or_insert_with(|| {
                            groups.push(Vec::new());
                            groups.len() - 1
                        });
                        groups[index].push(row);
                    }
                }
                let mut out = Vec::new();
                for grows in &groups {
                    if let Some(h) = &op.condition {
                        if !sqlmod::truthy_group_expr(h, grows, &col_defs, &tables) { continue; }
                    }
                    out.push(op.exprs.iter()
                        .map(|e| sqlmod::eval_group_expr(e, grows, &col_defs, &tables))
                        .collect());
                }
                current = out;
                col_defs = vec![];
                tables = vec![];
            }
            OpKind::Distinct => {
                let mut seen = std::collections::HashSet::new();
                current.retain(|r| seen.insert(sqlmod::row_key(r)));
            }
            OpKind::Sort => {
                current.sort_by(|a, b| {
                    for (idx, asc, nulls_first) in &op.order {
                        let av = a.get(*idx).cloned().unwrap_or(Value::Null);
                        let bv = b.get(*idx).cloned().unwrap_or(Value::Null);
                        if av.is_null() || bv.is_null() {
                            if av.is_null() && bv.is_null() { continue; }
                            // NULL placement is independent of ASC/DESC.
                            return if av.is_null() { if *nulls_first { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater } }
                                   else if *nulls_first { std::cmp::Ordering::Greater } else { std::cmp::Ordering::Less };
                        }
                        let o = sqlmod::cmp_val(&av, &bv);
                        let o = if *asc { o } else { o.reverse() };
                        if o != std::cmp::Ordering::Equal { return o; }
                    }
                    std::cmp::Ordering::Equal
                });
            }
            OpKind::Limit => {
                if let Some(Expr::Lit(Value::Int(n))) = op.exprs.first() {
                    if *n >= 0 { current.truncate(*n as usize); }
                }
            }
            OpKind::Fetch => {
                if let Some((limit, offset, with_ties)) = op.fetch {
                    if offset > 0 { let skip = offset as usize; current.drain(..skip.min(current.len())); }
                    let limit = if op.fetch_percent && limit >= 0 {
                        ((limit as f64 * current.len() as f64) / 100.0).round() as i64
                    } else { limit };
                    if limit >= 0 {
                        if with_ties && !op.order.is_empty() && current.len() > limit as usize {
                            let cutoff = current[limit as usize - 1].clone();
                            let mut keep = limit as usize;
                            while keep < current.len()
                                && op.order.iter().all(|(idx, _, _)| sqlmod::cmp_val(&current[keep][*idx], &cutoff[*idx]) == std::cmp::Ordering::Equal) {
                                keep += 1;
                            }
                            current.truncate(keep);
                        } else {
                            current.truncate(limit as usize);
                        }
                    }
                }
            }
        }
    }
    RunResult { rows: current }
}

/// Resolve a join key column against the combined column defs, preferring the
/// named owning table when the reference was qualified.
fn resolve_col(col_defs: &[Column], tabs: &[String], want_table: &str, want_col: &str) -> Result<usize, String> {
    if !want_table.is_empty() {
        if let Some(i) = (0..col_defs.len()).find(|&i| {
            tabs.get(i).map(|t| t.eq_ignore_ascii_case(want_table)).unwrap_or(false)
                && col_defs[i].name.eq_ignore_ascii_case(want_col)
        }) {
            return Ok(i);
        }
    }
    col_defs.iter().position(|c| c.name.eq_ignore_ascii_case(want_col))
        .ok_or_else(|| format!("ORA-00904: invalid identifier: {}", want_col))
}

/// Scan the primary table (or DUAL) and apply each join spec in order,
/// producing combined rows plus qualified column defs.
pub(crate) fn build_base(store: &Store, tables: &[String], joins: &[JoinSpec]) -> Result<(Vec<Vec<Value>>, Vec<Column>, Vec<String>), String> {
    build_projected_base(store, tables, joins, None, None)
}

fn build_projected_base(
    store: &Store, tables: &[String], joins: &[JoinSpec],
    required: Option<&std::collections::HashSet<String>>,
    early: Option<&Expr>,
) -> Result<(Vec<Vec<Value>>, Vec<Column>, Vec<String>), String> {
    let primary = tables.first().cloned().unwrap_or_else(|| "DUAL".to_string());
    let (mut rows, mut col_defs, mut tabs): (Vec<Vec<Value>>, Vec<Column>, Vec<String>) =
        if primary.eq_ignore_ascii_case("DUAL") && joins.is_empty() {
            (vec![vec![Value::Text("X".into())]],
             vec![Column { name: "DUMMY".into(), ty: ColTy::Text, len: 1, ..Default::default() }],
             vec!["DUAL".into()])
        } else {
            match store.db.table(&primary) {
                Some(t) if required.is_some() => {
                    let kept = join::columns(&t.cols, required);
                    let columns = kept.iter().map(|&i| t.cols[i].clone()).collect();
                    let rows = t.rows.iter().map(|row| kept.iter().map(|&i| row.get(i)
                        .cloned().unwrap_or(Value::Null)).collect()).collect();
                    (rows, columns, vec![primary.clone(); kept.len()])
                }
                Some(t) => (t.rows.clone(), t.cols.clone(), vec![primary.clone(); t.cols.len()]),
                None => return Err(format!("ORA-00942: table or view does not exist ({})", primary)),
            }
        };
    for spec in joins {
        // Reduce the left input before multiplying it by matching right rows.
        // The full WHERE still runs after the last join.
        let schema = sqlmod::RowCtx::new(&col_defs, &[], &tabs);
        if let Some(test) = early.and_then(|e| filter::Filter::bind(e, &schema, true)) {
            rows.retain(|row| test.matches(row));
        }
        let rhs_name = spec.rhs_table.clone();
        let rt = store.db.table(&rhs_name)
            .ok_or_else(|| format!("ORA-00942: table or view does not exist ({})", rhs_name))?;
        let left_w = col_defs.len();
        // Combined definitions for evaluating a general ON expression.
        let kept = join::columns(&rt.cols, required);
        let mut combined_defs = col_defs.clone();
        combined_defs.extend(kept.iter().map(|&i| rt.cols[i].clone()));
        let mut combined_tabs = tabs.clone();
        combined_tabs.extend(std::iter::repeat(rhs_name.clone()).take(kept.len()));
        let lhs_idx = if spec.on_expr.is_some() || spec.lhs_col.is_empty() { None } else { Some(resolve_col(&col_defs, &tabs, &spec.lhs_table, &spec.lhs_col)?) };
        let rhs_idx = if spec.on_expr.is_some() || spec.rhs_col.is_empty() { None } else {
            Some(rt.cols.iter().position(|c| c.name.eq_ignore_ascii_case(&spec.rhs_col))
                .ok_or_else(|| format!("ORA-00904: invalid identifier: {}", spec.rhs_col))?)
        };
        // NATURAL JOIN matches on every column name present on both sides.
        let natural_pairs: Vec<(usize, usize)> = if spec.kind.starts_with("NATURAL") {
            col_defs.iter().enumerate().filter_map(|(li, c)| {
                rt.cols.iter().position(|rc| rc.name.eq_ignore_ascii_case(&c.name)).map(|ri| (li, ri))
            }).collect()
        } else { Vec::new() };
        let pairs = if spec.kind.starts_with("NATURAL") {
            natural_pairs
        } else {
            lhs_idx.zip(rhs_idx).into_iter().collect()
        };
        let probe = pairs.first().copied().or_else(|| {
            join::equality(spec.on_expr.as_ref()?, &combined_defs, &combined_tabs, left_w)
        });
        let index = probe.and_then(|pair| join::Index::build(&rows, &rt.rows, pair));
        let mut next: Vec<Vec<Value>> = Vec::new();
        let mut right_used = vec![false; rt.rows.len()];
        for lrow in &rows {
            let mut matched = false;
            let visit = |ri: usize| {
                let rrow = &rt.rows[ri];
                if !pairs.iter().all(|&(a, b)| {
                    matches!((lrow.get(a), rrow.get(b)), (Some(x), Some(y))
                        if !x.is_null() && !y.is_null() && sqlmod::cmp_val(x,y).is_eq())
                }) { return; }
                let mut row = Vec::with_capacity(lrow.len() + kept.len());
                row.extend_from_slice(lrow);
                row.extend(kept.iter().map(|&i| rrow.get(i).cloned().unwrap_or(Value::Null)));
                if let Some(on) = &spec.on_expr {
                    let ctx = sqlmod::RowCtx::new(&combined_defs, &row, &combined_tabs);
                    if !sqlmod::truthy_expr(on, &ctx) { return; }
                }
                next.push(row);
                matched = true;
                right_used[ri] = true;
            };
            if let Some(index) = &index {
                index.matches(lrow).iter().copied().for_each(visit);
            } else {
                (0..rt.rows.len()).for_each(visit);
            }
            if !matched && (spec.kind == "LEFT" || spec.kind == "FULL" || spec.kind == "NATURAL_LEFT" || spec.kind == "NATURAL_FULL") {
                let mut row = lrow.clone();
                row.extend(std::iter::repeat(Value::Null).take(kept.len()));
                next.push(row);
            }
        }
        if spec.kind == "RIGHT" || spec.kind == "FULL" || spec.kind == "NATURAL_RIGHT" || spec.kind == "NATURAL_FULL" {
            for (ri, rrow) in rt.rows.iter().enumerate() {
                if !right_used[ri] {
                    let mut row = vec![Value::Null; left_w];
                    row.extend(kept.iter().map(|&i| rrow.get(i).cloned().unwrap_or(Value::Null)));
                    next.push(row);
                }
            }
        }
        rows = next;
        col_defs = combined_defs;
        tabs = combined_tabs;
    }
    Ok((rows, col_defs, tabs))
}

/// Expand `*` / `T.*` select items into concrete qualified column refs and
/// collect the output column names.
fn expand_select(cols: &[String], exprs: &[Expr], col_defs: &[Column], tabs: &[String]) -> Result<(Vec<String>, Vec<Expr>), String> {
    let mut out_cols = Vec::new();
    let mut out_exprs = Vec::new();
    for (i, c) in cols.iter().enumerate() {
        if c == "*" {
            for (j, col) in col_defs.iter().enumerate() {
                let t = tabs.get(j).cloned().unwrap_or_default();
                out_cols.push(col.name.clone());
                out_exprs.push(Expr::Col(format!("{}.{}", t, col.name)));
            }
        } else if let Some(t) = c.strip_suffix(".*") {
            let mut found = false;
            for (j, col) in col_defs.iter().enumerate() {
                if tabs.get(j).map(|x| x.eq_ignore_ascii_case(t)).unwrap_or(false) {
                    out_cols.push(col.name.clone());
                    out_exprs.push(Expr::Col(format!("{}.{}", tabs[j], col.name)));
                    found = true;
                }
            }
            if !found { return Err(format!("ORA-00904: invalid identifier: {}", c)); }
        } else {
            out_cols.push(c.clone());
            // Direct-AST statements may carry column names without a matching
            // expression vector; fall back to a column reference by name.
            out_exprs.push(exprs.get(i).cloned().unwrap_or_else(|| Expr::Col(c.clone())));
        }
    }
    Ok((out_cols, out_exprs))
}

/// Execute a SELECT (or compound query) to output columns + rows, or an
/// Oracle-style error message.
/// Resolve subqueries in an expression tree to plain literals/lists before
/// row evaluation (eval has no store access). Scalar subqueries must return
/// at most one row with one column; IN-subqueries reduce to an `In` list;
/// EXISTS becomes a boolean literal. Correlated subqueries are not
/// supported: outer references surface as ORA-00904 from the inner query.
fn resolve_subqueries(expr: &Expr, store: &mut Store) -> Result<Expr, String> {
    match expr {
        Expr::Subquery(query) => {
            let (_cols, rows) = select_rows(store, query)?;
            if rows.len() > 1 { return Err("ORA-01427: single-row subquery returns more than one row".to_string()); }
            let row = rows.first();
            match row {
                None => Ok(Expr::Lit(Value::Null)),
                Some(r) if r.len() != 1 => Err("ORA-01425: single-row subquery returns more than one column".to_string()),
                Some(r) => Ok(Expr::Lit(r[0].clone())),
            }
        }
        Expr::InSubquery { expr, subquery, negated } => {
            let (_cols, rows) = select_rows(store, subquery)?;
            let list = rows.iter().map(|r| Expr::Lit(r.first().cloned().unwrap_or(Value::Null))).collect();
            Ok(Expr::In { expr: resolve_subqueries(expr, store)?.into(), list, negated: *negated })
        }
        Expr::Exists(query) => {
            let (_cols, rows) = select_rows(store, query)?;
            Ok(Expr::Lit(Value::Bool(!rows.is_empty())))
        }
        Expr::Quantified { op, left, subquery, all } => {
            // Collect the first column of each subquery row; the comparison
            // itself is evaluated per row in `eval`.
            let (_cols, rows) = select_rows(store, subquery)?;
            Ok(Expr::QuantifiedValues {
                op: op.clone(),
                left: Box::new(resolve_subqueries(left, store)?),
                values: rows.iter().map(|r| r.first().cloned().unwrap_or(Value::Null)).collect(),
                all: *all,
            })
        }
        Expr::QuantifiedValues { op, left, values, all } => Ok(Expr::QuantifiedValues {
            op: op.clone(),
            left: Box::new(resolve_subqueries(left, store)?),
            values: values.clone(),
            all: *all,
        }),
        Expr::Bin { op, left, right } => Ok(Expr::Bin {
            op: op.clone(),
            left: Box::new(resolve_subqueries(left, store)?),
            right: Box::new(resolve_subqueries(right, store)?),
        }),
        Expr::Un { op, inner } => Ok(Expr::Un { op: op.clone(), inner: Box::new(resolve_subqueries(inner, store)?) }),
        Expr::Call { name, args, distinct } => Ok(Expr::Call {
            name: name.clone(),
            args: args.iter().map(|a| resolve_subqueries(a, store)).collect::<Result<Vec<_>, _>>()?,
            distinct: *distinct,
        }),
        Expr::Case { base, whens, else_ } => Ok(Expr::Case {
            base: match base { Some(b) => Some(Box::new(resolve_subqueries(b, store)?)), None => None },
            whens: { let mut out = Vec::with_capacity(whens.len());
                     for (w, r) in whens { out.push((resolve_subqueries(w, store)?, resolve_subqueries(r, store)?)); }
                     out },
            else_: match else_ { Some(e) => Some(Box::new(resolve_subqueries(e, store)?)), None => None },
        }),
        Expr::Cast { expr, ty } => Ok(Expr::Cast { expr: Box::new(resolve_subqueries(expr, store)?), ty: ty.clone() }),
        Expr::In { expr, list, negated } => Ok(Expr::In {
            expr: Box::new(resolve_subqueries(expr, store)?),
            list: list.iter().map(|a| resolve_subqueries(a, store)).collect::<Result<Vec<_>, _>>()?,
            negated: *negated,
        }),
        Expr::Like { expr, pattern, escape, negated } => Ok(Expr::Like {
            expr: Box::new(resolve_subqueries(expr, store)?),
            pattern: Box::new(resolve_subqueries(pattern, store)?),
            escape: match escape { Some(e) => Some(Box::new(resolve_subqueries(e, store)?)), None => None },
            negated: *negated,
        }),
        Expr::Between { expr, lo, hi, negated } => Ok(Expr::Between {
            expr: Box::new(resolve_subqueries(expr, store)?),
            lo: Box::new(resolve_subqueries(lo, store)?),
            hi: Box::new(resolve_subqueries(hi, store)?),
            negated: *negated,
        }),
        Expr::IsNull { expr, negated } => Ok(Expr::IsNull { expr: Box::new(resolve_subqueries(expr, store)?), negated: *negated }),
        other => Ok(other.clone()),
    }
}

/// Resolve ORDER BY keys (names or 1-based positions) against output columns.
fn resolve_order(order: &[(String, bool, bool)], out_cols: &[String]) -> Result<Vec<(usize, bool, bool)>, String> {
    let mut idxs = Vec::new();
    for (key, asc, nulls_first) in order {
        let idx = if let Ok(n) = key.parse::<usize>() {
            if n == 0 { return Err(format!("ORA-00904: invalid identifier: {}", key)); }
            n - 1
        } else {
            out_cols.iter().position(|c| c.eq_ignore_ascii_case(key))
                .ok_or_else(|| format!("ORA-00904: invalid identifier: {}", key))?
        };
        if idx >= out_cols.len() { return Err(format!("ORA-00904: invalid identifier: {}", key)); }
        idxs.push((idx, *asc, *nulls_first));
    }
    Ok(idxs)
}

fn contains_window(e: &Expr) -> bool {
    match e {
        Expr::Window { .. } => true,
        Expr::Bin { left, right, .. } => contains_window(left) || contains_window(right),
        Expr::Un { inner, .. } => contains_window(inner),
        Expr::Call { args, .. } => args.iter().any(contains_window),
        Expr::Case { base, whens, else_ } => base.as_ref().map(|b| contains_window(b)).unwrap_or(false)
            || whens.iter().any(|(w, r)| contains_window(w) || contains_window(r))
            || else_.as_ref().map(|e| contains_window(e)).unwrap_or(false),
        Expr::Cast { expr, .. } => contains_window(expr),
        Expr::In { expr, list, .. } => contains_window(expr) || list.iter().any(contains_window),
        Expr::Like { expr, pattern, escape, .. } => contains_window(expr) || contains_window(pattern)
            || escape.as_ref().map(|e| contains_window(e)).unwrap_or(false),
        Expr::Between { expr, lo, hi, .. } => contains_window(expr) || contains_window(lo) || contains_window(hi),
        Expr::IsNull { expr, .. } => contains_window(expr),
        _ => false,
    }
}

/// Evaluate one window expression over every row; returns one value per row.
fn eval_window(win: &Expr, rows: &[Vec<Value>], col_defs: &[Column], tabs: &[String]) -> Vec<Value> {
    let (func, args, partition_by, order_by) = match win {
        Expr::Window { func, args, partition_by, order_by } => (func, args, partition_by, order_by),
        _ => return vec![Value::Null; rows.len()],
    };
    // Partition row indices by the PARTITION BY key values.
    let mut partitions: Vec<(Vec<Value>, Vec<usize>)> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let key: Vec<Value> = partition_by.iter()
            .map(|k| sqlmod::eval(k, &sqlmod::RowCtx::new(col_defs, r, tabs))).collect();
        match partitions.iter_mut().find(|(k, _)| k.iter().zip(key.iter()).all(|(a, b)| a.to_text() == b.to_text())) {
            Some((_, idxs)) => idxs.push(i),
            None => partitions.push((key, vec![i])),
        }
    }
    let mut out: Vec<Value> = vec![Value::Null; rows.len()];
    for (_, idxs) in &partitions {
        // Sort partition rows by the ORDER BY keys (stable).
        let mut sorted = idxs.clone();
        sorted.sort_by(|&a, &b| {
            for (key_expr, asc) in order_by {
                let av = sqlmod::eval(key_expr, &sqlmod::RowCtx::new(col_defs, &rows[a], tabs));
                let bv = sqlmod::eval(key_expr, &sqlmod::RowCtx::new(col_defs, &rows[b], tabs));
                let o = sqlmod::cmp_val(&av, &bv);
                let o = if *asc { o } else { o.reverse() };
                if o != std::cmp::Ordering::Equal { return o; }
            }
            std::cmp::Ordering::Equal
        });
        let key_of = |i: usize| -> Vec<Value> {
            order_by.iter().map(|(k, _)| sqlmod::eval(k, &sqlmod::RowCtx::new(col_defs, &rows[i], tabs))).collect()
        };
        match func.as_str() {
            "ROW_NUMBER" => {
                for (pos, &i) in sorted.iter().enumerate() { out[i] = Value::Int(pos as i64 + 1); }
            }
            "RANK" | "DENSE_RANK" => {
                let mut rank = 0i64;
                let mut prev: Option<Vec<Value>> = None;
                for (pos, &i) in sorted.iter().enumerate() {
                    let k = key_of(i);
                    if prev.as_ref().map(|p| p.iter().zip(k.iter()).all(|(a, b)| a.to_text() == b.to_text())).unwrap_or(false) {
                        // same key as previous row: RANK keeps the earlier rank
                        out[i] = out[sorted[pos - 1]].clone();
                    } else {
                        rank = if func == "RANK" { pos as i64 + 1 } else { rank + 1 };
                        out[i] = Value::Int(rank);
                    }
                    prev = Some(k);
                }
            }
            "COUNT" | "SUM" | "AVG" | "MIN" | "MAX" => {
                let part_rows: Vec<Vec<Value>> = idxs.iter().map(|&i| rows[i].clone()).collect();
                let v = sqlmod::eval_agg(func, args, false, &part_rows, col_defs, tabs);
                for &i in idxs { out[i] = v.clone(); }
            }
            _ => {}
        }
    }
    out
}

/// Compute every distinct window expression in `proj` over `rows`,
/// keyed by its Debug representation.
fn compute_window_values(proj: &[Expr], rows: &[Vec<Value>], col_defs: &[Column], tabs: &[String])
    -> std::collections::HashMap<String, Vec<Value>> {
    let mut values = std::collections::HashMap::new();
    fn collect_windows(e: &Expr, found: &mut Vec<Expr>) {
        if matches!(e, Expr::Window { .. }) { found.push(e.clone()); return; }
        match e {
            Expr::Bin { left, right, .. } => { collect_windows(left, found); collect_windows(right, found); }
            Expr::Un { inner, .. } => collect_windows(inner, found),
            Expr::Call { args, .. } => { for a in args { collect_windows(a, found); } }
            Expr::Case { base, whens, else_ } => {
                if let Some(b) = base { collect_windows(b, found); }
                for (w, r) in whens { collect_windows(w, found); collect_windows(r, found); }
                if let Some(e) = else_ { collect_windows(e, found); }
            }
            Expr::Cast { expr, .. } => collect_windows(expr, found),
            Expr::In { expr, list, .. } => { collect_windows(expr, found); for a in list { collect_windows(a, found); } }
            Expr::Like { expr, pattern, escape, .. } => { collect_windows(expr, found); collect_windows(pattern, found); if let Some(e) = escape { collect_windows(e, found); } }
            Expr::Between { expr, lo, hi, .. } => { collect_windows(expr, found); collect_windows(lo, found); collect_windows(hi, found); }
            Expr::IsNull { expr, .. } => collect_windows(expr, found),
            _ => {}
        }
    };
    let mut found = Vec::new();
    for e in proj { collect_windows(e, &mut found); }
    for w in found {
        values.entry(format!("{:?}", w)).or_insert_with(|| eval_window(&w, rows, col_defs, tabs));
    }
    values
}

/// Replace every Window node in `expr` with the precomputed value for row `idx`.
fn substitute_windows(expr: &Expr, idx: usize, values: &std::collections::HashMap<String, Vec<Value>>) -> Expr {
    if matches!(expr, Expr::Window { .. }) {
        return values.get(&format!("{:?}", expr)).and_then(|v| v.get(idx).cloned()).map(Expr::Lit).unwrap_or(Expr::Lit(Value::Null));
    }
    match expr {
        Expr::Bin { op, left, right } => Expr::Bin { op: op.clone(), left: Box::new(substitute_windows(left, idx, values)), right: Box::new(substitute_windows(right, idx, values)) },
        Expr::Un { op, inner } => Expr::Un { op: op.clone(), inner: Box::new(substitute_windows(inner, idx, values)) },
        Expr::Call { name, args, distinct } => Expr::Call { name: name.clone(), args: args.iter().map(|a| substitute_windows(a, idx, values)).collect(), distinct: *distinct },
        Expr::Case { base, whens, else_ } => Expr::Case {
            base: base.as_ref().map(|b| Box::new(substitute_windows(b, idx, values))),
            whens: whens.iter().map(|(w, r)| (substitute_windows(w, idx, values), substitute_windows(r, idx, values))).collect(),
            else_: else_.as_ref().map(|e| Box::new(substitute_windows(e, idx, values))),
        },
        Expr::Cast { expr, ty } => Expr::Cast { expr: Box::new(substitute_windows(expr, idx, values)), ty: ty.clone() },
        Expr::In { expr, list, negated } => Expr::In { expr: Box::new(substitute_windows(expr, idx, values)), list: list.iter().map(|a| substitute_windows(a, idx, values)).collect(), negated: *negated },
        Expr::Like { expr, pattern, escape, negated } => Expr::Like {
            expr: Box::new(substitute_windows(expr, idx, values)),
            pattern: Box::new(substitute_windows(pattern, idx, values)),
            escape: escape.as_ref().map(|e| Box::new(substitute_windows(e, idx, values))),
            negated: *negated,
        },
        Expr::Between { expr, lo, hi, negated } => Expr::Between {
            expr: Box::new(substitute_windows(expr, idx, values)),
            lo: Box::new(substitute_windows(lo, idx, values)),
            hi: Box::new(substitute_windows(hi, idx, values)),
            negated: *negated,
        },
        Expr::IsNull { expr, negated } => Expr::IsNull { expr: Box::new(substitute_windows(expr, idx, values)), negated: *negated },
        other => other.clone(),
    }
}


/// Depth-first hierarchical traversal: roots satisfy `start`, children
/// satisfy `cond` with PRIOR evaluated against the parent row. Returns
/// (row, root row, LEVEL) triples. Without START WITH every row is a root.
fn hierarchical_rows(rows: &[Vec<Value>], col_defs: &[Column], tabs: &[String], cond: &Expr, start: Option<&Expr>, nocycle: bool) -> Vec<(Vec<Value>, Vec<Value>, i64)> {
    let mut out: Vec<(Vec<Value>, Vec<Value>, i64)> = Vec::new();
    fn visit(rows: &[Vec<Value>], col_defs: &[Column], tabs: &[String], cond: &Expr, nocycle: bool,
             parent_idx: usize, parent_row: &Vec<Value>, root_row: &Vec<Value>, level: i64,
             path: &mut Vec<usize>, out: &mut Vec<(Vec<Value>, Vec<Value>, i64)>) {
        let _ = parent_idx;
        let parent_ctx = sqlmod::RowCtx::new(col_defs, parent_row, tabs);
        for (child_idx, child_row) in rows.iter().enumerate() {
            if nocycle && path.contains(&child_idx) { continue; }
            let child_ctx = sqlmod::RowCtx::new(col_defs, child_row, tabs);
            let resolved = sqlmod::resolve_prior(cond, &parent_ctx);
            if sqlmod::truthy_expr(&resolved, &child_ctx) {
                out.push((child_row.clone(), root_row.to_vec(), level));
                path.push(child_idx);
                visit(rows, col_defs, tabs, cond, nocycle, child_idx, child_row, root_row, level + 1, path, out);
                path.pop();
            }
        }
    }
    for (idx, row) in rows.iter().enumerate() {
        let is_root = match start {
            Some(start_expr) => sqlmod::truthy_expr(start_expr, &sqlmod::RowCtx::new(col_defs, row, tabs)),
            None => true,
        };
        if is_root {
            out.push((row.clone(), row.clone(), 1));
            let mut path = vec![idx];
            visit(rows, col_defs, tabs, cond, nocycle, idx, row, row, 2, &mut path, &mut out);
        }
    }
    out
}

/// Rewrite `CONNECT_BY_ROOT(col)` calls in a projection expression into
/// references to the synthetic `__ROOT_<col>` columns appended during
/// hierarchical traversal.
fn rewrite_connect_by_root(expr: &Expr) -> Expr {
    match expr {
        Expr::Call { name, args, .. } if name.eq_ignore_ascii_case("CONNECT_BY_ROOT") => {
            if let Some(Expr::Col(col)) = args.first() {
                return Expr::Col(format!("__ROOT_{}", col));
            }
            Expr::Lit(Value::Null)
        }
        Expr::Bin { op, left, right } => Expr::Bin { op: op.clone(), left: Box::new(rewrite_connect_by_root(left)), right: Box::new(rewrite_connect_by_root(right)) },
        Expr::Un { op, inner } => Expr::Un { op: op.clone(), inner: Box::new(rewrite_connect_by_root(inner)) },
        Expr::Call { name, args, distinct } => Expr::Call { name: name.clone(), args: args.iter().map(rewrite_connect_by_root).collect(), distinct: *distinct },
        Expr::In { expr, list, negated } => Expr::In { expr: Box::new(rewrite_connect_by_root(expr)), list: list.iter().map(rewrite_connect_by_root).collect(), negated: *negated },
        Expr::Like { expr, pattern, escape, negated } => Expr::Like { expr: Box::new(rewrite_connect_by_root(expr)), pattern: Box::new(rewrite_connect_by_root(pattern)), escape: escape.as_ref().map(|e| Box::new(rewrite_connect_by_root(e))), negated: *negated },
        Expr::Between { expr, lo, hi, negated } => Expr::Between { expr: Box::new(rewrite_connect_by_root(expr)), lo: Box::new(rewrite_connect_by_root(lo)), hi: Box::new(rewrite_connect_by_root(hi)), negated: *negated },
        Expr::IsNull { expr, negated } => Expr::IsNull { expr: Box::new(rewrite_connect_by_root(expr)), negated: *negated },
        Expr::DistinctFrom { left, right, negated } => Expr::DistinctFrom { left: Box::new(rewrite_connect_by_root(left)), right: Box::new(rewrite_connect_by_root(right)), negated: *negated },
        Expr::Case { base, whens, else_ } => Expr::Case {
            base: base.as_ref().map(|b| Box::new(rewrite_connect_by_root(b))),
            whens: whens.iter().map(|(w, r)| (rewrite_connect_by_root(w), rewrite_connect_by_root(r))).collect(),
            else_: else_.as_ref().map(|e| Box::new(rewrite_connect_by_root(e))),
        },
        Expr::Cast { expr, ty } => Expr::Cast { expr: Box::new(rewrite_connect_by_root(expr)), ty: ty.clone() },
        other => other.clone(),
    }
}

fn collect_root_cols(expr: &Expr, found: &mut Vec<String>) {
    match expr {
        Expr::Call { name, args, .. } if name.eq_ignore_ascii_case("CONNECT_BY_ROOT") => {
            if let Some(Expr::Col(col)) = args.first() {
                if !found.iter().any(|c| c.eq_ignore_ascii_case(col)) { found.push(col.clone()); }
            }
            for arg in args { collect_root_cols(arg, found); }
        }
        Expr::Bin { left, right, .. } => { collect_root_cols(left, found); collect_root_cols(right, found); }
        Expr::Un { inner, .. } => collect_root_cols(inner, found),
        Expr::Call { args, .. } => { for arg in args { collect_root_cols(arg, found); } }
        Expr::In { expr, list, .. } => { collect_root_cols(expr, found); for e in list { collect_root_cols(e, found); } }
        Expr::Like { expr, pattern, escape, .. } => { collect_root_cols(expr, found); collect_root_cols(pattern, found); if let Some(e) = escape { collect_root_cols(e, found); } }
        Expr::Between { expr, lo, hi, .. } => { collect_root_cols(expr, found); collect_root_cols(lo, found); collect_root_cols(hi, found); }
        Expr::IsNull { expr, .. } => collect_root_cols(expr, found),
        Expr::DistinctFrom { left, right, .. } => { collect_root_cols(left, found); collect_root_cols(right, found); }
        Expr::Case { base, whens, else_ } => {
            if let Some(b) = base { collect_root_cols(b, found); }
            for (w, r) in whens { collect_root_cols(w, found); collect_root_cols(r, found); }
            if let Some(e) = else_ { collect_root_cols(e, found); }
        }
        Expr::Cast { expr, .. } => collect_root_cols(expr, found),
        _ => {}
    }
}

/// Apply PIVOT / UNPIVOT to projected rows by output column name.
fn apply_pivot(out_cols: &[String], rows: &[Vec<Value>], spec: &crate::sql::ast::PivotSpec) -> (Vec<String>, Vec<Vec<Value>>) {
    let col_defs: Vec<Column> = out_cols.iter().map(|c| Column { name: c.clone(), ty: ColTy::Text, len: 0, ..Default::default() }).collect();
    if !spec.unpivot {
        let Some(for_idx) = out_cols.iter().position(|c| c.eq_ignore_ascii_case(&spec.for_col)) else {
            return (out_cols.to_vec(), rows.to_vec());
        };
        let keep_idx: Vec<usize> = (0..out_cols.len()).filter(|&i| i != for_idx).collect();
        let mut new_cols: Vec<String> = keep_idx.iter().map(|&i| out_cols[i].clone()).collect();
        new_cols.extend(spec.values.iter().map(|v| v.to_text()));
        let mut groups: Vec<(Vec<Value>, Vec<Vec<Value>>)> = Vec::new();
        for row in rows {
            let key: Vec<Value> = keep_idx.iter().map(|&i| row.get(i).cloned().unwrap_or(Value::Null)).collect();
            match groups.iter().position(|(k, _)| k.iter().zip(key.iter()).all(|(a, b)| a.to_text() == b.to_text())) {
                Some(pi) => groups[pi].1.push(row.clone()),
                None => groups.push((key, vec![row.clone()])),
            }
        }
        let mut out = Vec::new();
        for (key, grows) in &groups {
            let mut new_row = key.clone();
            for pivot_value in &spec.values {
                let subset: Vec<Vec<Value>> = grows.iter()
                    .filter(|r| r.get(for_idx).map(|v| v.to_text() == pivot_value.to_text()).unwrap_or(false))
                    .cloned().collect();
                new_row.push(sqlmod::eval_agg(&spec.agg, std::slice::from_ref(&spec.agg_arg), false, &subset, &col_defs, &[]));
            }
            out.push(new_row);
        }
        return (new_cols, out);
    }
    let unpivot_idx: Vec<usize> = spec.values.iter().filter_map(|v| {
        out_cols.iter().position(|c| c.eq_ignore_ascii_case(&v.to_text()))
    }).collect();
    let keep_idx: Vec<usize> = (0..out_cols.len()).filter(|i| !unpivot_idx.contains(i)).collect();
    let mut new_cols: Vec<String> = keep_idx.iter().map(|&i| out_cols[i].clone()).collect();
    new_cols.push(spec.name_col.clone());
    new_cols.push(spec.value_col.clone());
    let mut out = Vec::new();
    for row in rows {
        for &idx in &unpivot_idx {
            let value = row.get(idx).cloned().unwrap_or(Value::Null);
            if value.is_null() && !spec.include_nulls { continue; }
            let mut new_row: Vec<Value> = keep_idx.iter().map(|&i| row.get(i).cloned().unwrap_or(Value::Null)).collect();
            new_row.push(Value::Text(out_cols[idx].clone()));
            new_row.push(value);
            out.push(new_row);
        }
    }
    (new_cols, out)
}

pub fn select_rows(store: &mut Store, stmt: &Statement) -> Result<(Vec<String>, Vec<Vec<Value>>), String> {
    match stmt {
        Statement::Select { tables, joins, cols, select_exprs, where_expr, group_by, having, order, limit, distinct, for_update, derived, offset, fetch_with_ties, grouping_sets, fetch_percent, sample, connect_by, connect_start, connect_nocycle, pivot, model_rules } => {
            let _ = for_update; // parsed; row locking is out of scope for the clone
            // Materialize derived tables / CTEs in definition order, then run
            // the query; materialized tables are removed on every exit path.
            let mut materialized: Vec<String> = Vec::new();
            let result = (|| -> Result<(Vec<String>, Vec<Vec<Value>>), String> {
                // Views referenced by this query are materialized like derived
                // tables (in FROM and JOIN positions), then cleaned up below.
                let mut all_derived: Vec<(String, Box<Statement>)> = derived.clone();
                let mut view_names: Vec<String> = tables.clone();
                view_names.extend(joins.iter().map(|j| j.rhs_table.clone()));
                for view_name in view_names {
                    if store.db.table(&view_name).is_none() {
                        if let Some((_, view_query)) = store.db.views.iter().find(|(n, _)| n.eq_ignore_ascii_case(&view_name)) {
                            all_derived.push((view_name.clone(), Box::new(view_query.clone())));
                        }
                    }
                }
                for (name, query) in &all_derived {
                    let (dcols, drows) = select_rows(store, query)?;
                    let dcol_defs: Vec<Column> = dcols.iter().map(|c| {
                        let ty = drows.iter().find_map(|r| r.first().and_then(|v| match v { Value::Int(_) => Some(ColTy::Int), Value::Float(_) => Some(ColTy::Float), _ => None })).unwrap_or(ColTy::Text);
                        Column { name: c.clone(), ty, len: 0, ..Default::default() }
                    }).collect();
                    store.db.tables.retain(|t| !t.name.eq_ignore_ascii_case(name));
                    store.db.add_table(crate::sql::ast::Table { name: name.clone(), cols: dcol_defs, rows: drows, ..Default::default() });
                    materialized.push(name.clone());
                }
                let where_expr = match where_expr {
                    Some(w) => Some(resolve_subqueries(w, store)?),
                    None => None,
                };
                // Plain tables can stay resident until the Scan op consumes
                // the predicate. Other sources need materialization first.
                let resident = joins.is_empty() && sample.is_none() && connect_by.is_none()
                    && tables.first().is_some_and(|name| !name.eq_ignore_ascii_case("DUAL"));
                let (mut rows, mut col_defs, tabs) = if resident {
                    let name = &tables[0];
                    let table = store.db.table(name)
                        .ok_or_else(|| format!("ORA-00942: table or view does not exist ({name})"))?;
                    (Vec::new(), table.cols.clone(), vec![name.clone(); table.cols.len()])
                } else {
                    let required = if !joins.is_empty() && connect_by.is_none()
                        && grouping_sets.is_empty() && cols.len() == select_exprs.len()
                        && !cols.iter().any(|name| name == "*" || name.ends_with(".*")) {
                        join::required(joins, select_exprs.iter().chain(where_expr.iter())
                            .chain(group_by.iter()).chain(having.iter()))
                    } else { None };
                    let early = where_expr.as_ref().filter(|_| sample.is_none()
                        && joins.iter().all(|join| join.kind == "INNER")
                        && required.as_ref().is_some_and(|names| !names.contains("ROWNUM")));
                    build_projected_base(store, tables, joins, required.as_ref(), early)?
                };
                if let Some((percent, seed)) = sample {
                    // Deterministic LCG sampling (before WHERE, like Oracle).
                    let mut state: u64 = seed.unwrap_or(1) as u64 | 1;
                    let threshold = ((*percent).clamp(0, 100) as f64 / 100.0 * 10_000.0) as u64;
                    rows.retain(|_| {
                        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                        (state >> 33) % 10_000 < threshold
                    });
                }
                let (out_cols, mut proj_raw) = expand_select(cols, select_exprs, &col_defs, &tabs)?;
                if let Some(cond) = connect_by {
                    let cond = resolve_subqueries(cond, store)?;
                    let start = match connect_start { Some(s_) => Some(resolve_subqueries(s_, store)?), None => None };
                    let traversed = hierarchical_rows(&rows, &col_defs, &tabs, &cond, start.as_ref(), *connect_nocycle);
                    let mut root_cols: Vec<String> = Vec::new();
                    for e in &proj_raw { collect_root_cols(e, &mut root_cols); }
                    let mut augmented: Vec<Vec<Value>> = Vec::with_capacity(traversed.len());
                    for (row, root_row, level) in &traversed {
                        let mut new_row = row.clone();
                        new_row.push(Value::Int(*level));
                        for root_col in &root_cols {
                            let value = col_defs.iter().position(|c| c.name.eq_ignore_ascii_case(root_col))
                                .and_then(|i| root_row.get(i).cloned()).unwrap_or(Value::Null);
                            new_row.push(value);
                        }
                        augmented.push(new_row);
                    }
                    rows = augmented;
                    col_defs.push(Column { name: "LEVEL".into(), ty: ColTy::Int, len: 0, ..Default::default() });
                    for root_col in &root_cols {
                        col_defs.push(Column { name: format!("__ROOT_{}", root_col), ty: ColTy::Text, len: 0, ..Default::default() });
                    }
                    proj_raw = proj_raw.iter().map(rewrite_connect_by_root).collect();
                }
                let mut proj = Vec::with_capacity(proj_raw.len());
                for e in proj_raw { proj.push(resolve_subqueries(&e, store)?); }
                let mut resolved_group_by = Vec::with_capacity(group_by.len());
                for g in group_by { resolved_group_by.push(resolve_subqueries(g, store)?); }
                let group_by = resolved_group_by;
                let mut resolved_grouping_sets: Vec<Vec<Expr>> = Vec::with_capacity(grouping_sets.len());
                for set in grouping_sets {
                    let mut resolved_set = Vec::with_capacity(set.len());
                    for g in set { resolved_set.push(resolve_subqueries(g, store)?); }
                    resolved_grouping_sets.push(resolved_set);
                }
                let having = match having {
                    Some(h) => Some(resolve_subqueries(h, store)?),
                    None => None,
                };
                let need_group = !group_by.is_empty() || !grouping_sets.is_empty() || having.is_some() || proj.iter().any(sqlmod::has_agg);
                if !need_group && proj.iter().any(contains_window) {
                    // Window functions need the whole post-WHERE row set:
                    // run Scan+Filter, compute window values, then project.
                    let mut pre = Vec::new();
                    let mut scan = new_op(if resident { OpKind::Scan } else { OpKind::Seed });
                    scan.table = tables.first().cloned().unwrap_or_else(|| "DUAL".into());
                    scan.rows = rows;
                    scan.col_defs = col_defs.clone();
                    scan.tables = tabs.clone();
                    pre.push(scan);
                    if let Some(w) = &where_expr {
                        let mut f = new_op(OpKind::Filter);
                        f.condition = Some(w.clone());
                        pre.push(f);
                    }
                    let filtered = execute_ops(store, &mut pre).rows;
                    let window_values = compute_window_values(&proj, &filtered, &col_defs, &tabs);
                    let mut projected = Vec::with_capacity(filtered.len());
                    for (idx, r) in filtered.iter().enumerate() {
                        let mut ctx = sqlmod::RowCtx::new(&col_defs, r, &tabs);
                        ctx.rownum = idx as i64 + 1;
                        projected.push(proj.iter().map(|e| {
                            let e = substitute_windows(e, idx, &window_values);
                            sqlmod::eval(&e, &ctx)
                        }).collect());
                    }
                    let mut post = Vec::new();
                    let mut seed = new_op(OpKind::Seed);
                    seed.rows = projected;
                    post.push(seed);
                    if *distinct { post.push(new_op(OpKind::Distinct)); }
                    let order_idx = resolve_order(order, &out_cols)?;
                    if !order_idx.is_empty() {
                        let mut sort = new_op(OpKind::Sort);
                        sort.order = order_idx.clone();
                        post.push(sort);
                    }
                    if limit.is_some() || offset.is_some() {
                        let mut fetch = new_op(OpKind::Fetch);
                        fetch.fetch_percent = *fetch_percent;
                        fetch.fetch = Some((limit.unwrap_or(i64::MAX), offset.unwrap_or(0), *fetch_with_ties));
                        fetch.order = order_idx;
                        post.push(fetch);
                    }
                    return Ok((out_cols, execute_ops(store, &mut post).rows));
                }
            let mut ops = Vec::new();
            let mut scan = new_op(if resident { OpKind::Scan } else { OpKind::Seed });
            scan.table = tables.first().cloned().unwrap_or_else(|| "DUAL".into());
            scan.rows = rows;
            scan.col_defs = col_defs.clone();
            scan.tables = tabs.clone();
            ops.push(scan);
            if let Some(w) = where_expr {
                let mut f = new_op(OpKind::Filter);
                f.condition = Some(w.clone());
                ops.push(f);
            }
            if need_group {
                let mut g = new_op(OpKind::GroupBy);
                g.group_keys = group_by.clone();
                g.group_sets = resolved_grouping_sets.clone();
                g.exprs = proj.clone();
                g.condition = having.clone();
                g.cols = out_cols.clone();
                ops.push(g);
            } else {
                let mut p = new_op(OpKind::Project);
                p.exprs = proj.clone();
                p.cols = out_cols.clone();
                ops.push(p);
            }
            if *distinct { ops.push(new_op(OpKind::Distinct)); }
            // ORDER BY: resolve names/positions against the output columns.
            let order_idx = resolve_order(order, &out_cols)?;
            if !order_idx.is_empty() {
                let mut s = new_op(OpKind::Sort);
                s.order = order_idx.clone();
                ops.push(s);
            }
            if limit.is_some() || offset.is_some() {
                let mut fetch = new_op(OpKind::Fetch);
                fetch.fetch_percent = *fetch_percent;
                fetch.fetch = Some((limit.unwrap_or(i64::MAX), offset.unwrap_or(0), *fetch_with_ties));
                fetch.order = order_idx;
                ops.push(fetch);
            }
            let res = execute_ops(store, &mut ops);
            let mut model_rows = res.rows;
            if !model_rules.is_empty() {
                let model_defs: Vec<Column> = out_cols.iter().map(|c| Column { name: c.clone(), ty: ColTy::Text, len: 0, ..Default::default() }).collect();
                for rule in model_rules {
                    let Some(idx) = out_cols.iter().position(|c| c.eq_ignore_ascii_case(&rule.measure)) else { continue };
                    for row in model_rows.iter_mut() {
                        let _ = rule.dims.iter().map(|d| sqlmod::eval(d, &sqlmod::RowCtx::new(&model_defs, row, &[]))).collect::<Vec<_>>();
                        let new_value = sqlmod::eval(&rule.value, &sqlmod::RowCtx::new(&model_defs, row, &[]));
                        if idx < row.len() { row[idx] = new_value; }
                    }
                }
            }
            if let Some(spec) = pivot {
                let (pivoted_cols, pivoted_rows) = apply_pivot(&out_cols, &model_rows, spec);
                return Ok((pivoted_cols, pivoted_rows));
            }
            Ok((out_cols, model_rows))
            })();
            for name in &materialized {
                store.db.tables.retain(|t| !t.name.eq_ignore_ascii_case(name));
            }
            result
        }
        Statement::Compound { op, all, left, right, order, limit } => {
            let (lc, lr) = select_rows(store, left)?;
            let (rc, rr) = select_rows(store, right)?;
            if lc.len() != rc.len() { return Err("ORA-01789: Query has wrong number of result columns".to_string()); }
            let mut rows = sqlmod::combine_sets(op, *all, lr, rr);
            sqlmod::sort_and_limit_rows(&lc, &mut rows, order, *limit);
            Ok((lc, rows))
        }
        Statement::Error(msg) => Err(msg.clone()),
        _ => Err("ORA-00900: invalid SQL statement".to_string()),
    }
}

pub fn execute_select(store: &mut Store, stmt: &Statement) -> String {
    match select_rows(store, stmt) {
        Ok((cols, rows)) => format_result(&cols, &rows),
        Err(e) => e,
    }
}

pub fn format_result(cols: &[String], rows: &[Vec<Value>]) -> String {
    let mut out = format!("{} rows selected.\n", rows.len());
    if !rows.is_empty() {
        out.push_str(&cols.join(" | "));
        out.push('\n');
        for r in rows {
            out.push_str(&r.iter().map(|v| v.to_text()).collect::<Vec<_>>().join(" | "));
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod parse_tests {
    use sqlparser::dialect::OracleDialect;
    use sqlparser::parser::Parser;

    #[test]
    fn oracle_parse_select_dual() {
        let dialect = OracleDialect {};
        let stmts = Parser::parse_sql(&dialect, "SELECT 1 AS x FROM DUAL").unwrap();
        assert_eq!(stmts.len(), 1);
        let sqlparser::ast::Statement::Query(q) = &stmts[0] else { panic!("expected Query") };
        let sqlparser::ast::SetExpr::Select(select) = &*q.body else { panic!("expected Select") };
        assert_eq!(select.projection.len(), 1);
        match &select.projection[0] {
            sqlparser::ast::SelectItem::ExprWithAlias { expr, .. } => {
                if let sqlparser::ast::Expr::Value(v) = expr {
                    assert_eq!(v.value.to_string(), "1");
                } else { panic!("expected Value expr"); }
            }
            other => panic!("unexpected item {:?}", other),
        }
    }

    #[test]
    fn oracle_parse_create_table() {
        let dialect = OracleDialect {};
        let stmts = Parser::parse_sql(&dialect, "CREATE TABLE t (id NUMBER, name VARCHAR2(50))").unwrap();
        assert_eq!(stmts.len(), 1);
    }

    #[cfg(test)]
    mod native_tests {
        use crate::native;
        use crate::store::Store;
        use crate::sql::ast::{Statement, Column, ColTy, Value, Expr, TableConstraints};

        #[test]
        fn native_join_differential() {
            let cwd = std::env::current_dir().unwrap(); println!("TEST_CWD={:?}", cwd); let _ = std::fs::remove_dir_all("work/test-native-join"); let root = "work/test-native-join";
            let _ = std::fs::remove_dir_all(root);
            let mut st = Store::new(root);
            st.load();
            crate::sql::exec_stmt(&Statement::CreateTable("orders".into(), vec![
                Column { name: "id".into(), ty: ColTy::Int, len: 0, ..Default::default() },
                Column { name: "customer_id".into(), ty: ColTy::Int, len: 0, ..Default::default() },
                Column { name: "total".into(), ty: ColTy::Int, len: 0, ..Default::default() },
            ], TableConstraints::default()), &mut st);
            crate::sql::exec_stmt(&Statement::CreateTable("customers".into(), vec![
                Column { name: "id".into(), ty: ColTy::Int, len: 0, ..Default::default() },
                Column { name: "name".into(), ty: ColTy::Text, len: 0, ..Default::default() },
            ], TableConstraints::default()), &mut st);
            crate::sql::exec_stmt(&Statement::Insert("orders".into(), vec![], vec![
                vec![Expr::Lit(Value::Int(1)), Expr::Lit(Value::Int(10)), Expr::Lit(Value::Int(100))],
            ]), &mut st);
            crate::sql::exec_stmt(&Statement::Insert("customers".into(), vec![], vec![
                vec![Expr::Lit(Value::Int(10)), Expr::Lit(Value::Text("Acme".into()))],
            ]), &mut st);

            assert!(crate::native::load_native_join_so(), "native lib failed to load");
            let pflat: Vec<i32> = vec![1, 10, 100];
            let jflat: Vec<i32> = vec![10, 10];
            let mut out: Vec<i32> = vec![-1; 10];
            let n = native::native_join_wrapper(1, 3, pflat.as_ptr() as *mut i32, 1, 2, jflat.as_ptr() as *mut i32, 1, 0, out.as_mut_ptr(), 5);
            assert!(n >= 0, "native join failed n={}", n);
            assert!(out.contains(&10), "native output has customer key 10");
            let _ = std::fs::remove_dir_all(root);
        }
    }

}