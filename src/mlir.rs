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
// against output columns (name or 1-based position), and compiled compound
// queries (UNION / INTERSECT / MINUS / EXCEPT, with ALL multiset semantics).

pub mod expr;
mod join;
mod ordering;
pub(crate) use ordering::sort_materialized;
mod resident;
mod scope;
pub(crate) mod direct;
mod filter;
mod result;
pub use result::format_result;
pub(crate) use result::{format_bounded, render, ReplyText, REPLY_TOO_LARGE};
mod compound;
#[cfg(test)]
mod result_tests;

use crate::sql as sqlmod;
use crate::sql::ast::{Column, ColTy, Expr, JoinSpec, Statement, Table, TableConstraints, Value};
use crate::store::Store;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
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

mod pipeline;
pub use pipeline::execute_ops;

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

/// Extract one cross-table equality probe from top-level `AND` conjuncts
/// of a WHERE expression: a qualified `left_col = right_col` where the
/// left side resolves in the accumulated schema and the right side in the
/// table being joined. Returns (left column index, right table column
/// index). Only plain column references with matching owners qualify;
/// the full WHERE still runs afterwards, so this only prunes candidates.
fn extract_cross_equality(
    where_expr: &Expr,
    col_defs: &[Column],
    tabs: &[String],
    right_cols: &[Column],
    right_table: &str,
) -> Option<(usize, usize)> {
    let mut conjuncts = Vec::new();
    let mut stack = vec![where_expr];
    while let Some(expr) = stack.pop() {
        if let Expr::Bin { op, left, right } = expr {
            if op == "and" {
                stack.push(left);
                stack.push(right);
                continue;
            }
        }
        conjuncts.push(expr);
    }
    // TPC-H column names are unique across tables (p_*, ps_*, ...), so
    // resolve by name: prefer a qualified owner match, fall back to a
    // unique bare-name match on this side of the join.
    let resolve_left = |expr: &Expr| -> Option<usize> {
        let Expr::Col(name) = expr else { return None };
        let reference = sqlmod::column_ref::ColumnRef::parse(name);
        if let Some(owner) = reference.owner {
            if let Some(position) = col_defs.iter().zip(tabs.iter())
                .position(|(c, t)| t.eq_ignore_ascii_case(owner) && reference.matches(&c.name)) {
                return Some(position);
            }
        }
        let matches: Vec<usize> = col_defs.iter().enumerate()
            .filter(|(_, c)| reference.matches(&c.name)).map(|(i, _)| i).collect();
        if matches.len() == 1 { Some(matches[0]) } else { None }
    };
    let resolve_right = |expr: &Expr| -> Option<usize> {
        let Expr::Col(name) = expr else { return None };
        let reference = sqlmod::column_ref::ColumnRef::parse(name);
        if let Some(owner) = reference.owner {
            if !owner.eq_ignore_ascii_case(right_table) {
                return None;
            }
            return right_cols.iter().position(|c| reference.matches(&c.name));
        }
        let matches: Vec<usize> = right_cols.iter().enumerate()
            .filter(|(_, c)| reference.matches(&c.name)).map(|(i, _)| i).collect();
        if matches.len() == 1 { Some(matches[0]) } else { None }
    };
    for conjunct in conjuncts {
        let Expr::Bin { op, left, right } = conjunct else { continue };
        if op != "=" { continue; }
        if let (Some(a), Some(b)) = (resolve_left(left), resolve_right(right)) {
            return Some((a, b));
        }
        if let (Some(a), Some(b)) = (resolve_right(left), resolve_left(right)) {
            return Some((b, a));
        }
    }
    None
}

/// Reorder pure comma joins (all `CROSS`, no ON/USING) so each step
/// attaches a table that has a WHERE equality against an already
/// joined table, starting from the most connected table. Without
/// this, Q2's `part, supplier` first join materializes 2 billion
/// pairs before any equality is applied. Only the iteration order
/// changes; the full WHERE still runs afterwards.
fn reorder_comma_joins(
    store: &Store,
    tables: &[String],
    joins: &[JoinSpec],
    where_expr: Option<&Expr>,
) -> (Vec<String>, Vec<JoinSpec>) {
    let comma_only = !joins.is_empty()
        && joins.iter().all(|j| j.kind == "CROSS" && j.on_expr.is_none() && j.lhs_col.is_empty() && j.rhs_col.is_empty());
    let Some(where_expr) = where_expr.filter(|_| comma_only) else {
        return (tables.to_vec(), joins.to_vec());
    };
    let mut conjuncts = Vec::new();
    let mut stack = vec![where_expr];
    while let Some(expr) = stack.pop() {
        if let Expr::Bin { op, left, right } = expr {
            if op == "and" {
                stack.push(left);
                stack.push(right);
                continue;
            }
        }
        conjuncts.push(expr);
    }
    let all_tables: Vec<String> = std::iter::once(tables.first().cloned().unwrap_or_default())
        .chain(joins.iter().map(|j| j.rhs_table.clone())).collect();
    // Map each column name to its owning table (TPC-H names are unique
    // across the join set); qualified owners are resolved first.
    let table_of = |expr: &Expr| -> Option<String> {
        let Expr::Col(name) = expr else { return None };
        let reference = sqlmod::column_ref::ColumnRef::parse(name);
        if let Some(owner) = reference.owner {
            if all_tables.iter().any(|t| t.eq_ignore_ascii_case(owner)) {
                return Some(owner.to_string());
            }
        }
        let mut found: Option<String> = None;
        for table in &all_tables {
            let Some(definition) = store.db.table(table) else { continue };
            if definition.cols.iter().any(|c| reference.matches(&c.name)) {
                if found.is_some() { return None; } // ambiguous name
                found = Some(table.clone());
            }
        }
        found
    };
    let mut edges: Vec<(String, String)> = Vec::new();
    for conjunct in &conjuncts {
        if let Expr::Bin { op, left, right } = conjunct {
            if op == "=" {
                if let (Some(a), Some(b)) = (table_of(left), table_of(right)) {
                    if !a.eq_ignore_ascii_case(&b) { edges.push((a, b)); }
                }
            }
        }
    }
    if edges.is_empty() { return (tables.to_vec(), joins.to_vec()); }
    let degree = |name: &str| edges.iter().filter(|(a, b)| a.eq_ignore_ascii_case(name) || b.eq_ignore_ascii_case(name)).count();
    let mut order: Vec<String> = Vec::new();
    // Start from the most connected table; ties keep the original order.
    let mut best = (0usize, 0usize);
    for (index, name) in all_tables.iter().enumerate() {
        if degree(name) > best.0 { best = (degree(name), index); }
    }
    order.push(all_tables[best.1].clone());
    while order.len() < all_tables.len() {
        let next = all_tables.iter().find(|candidate| {
            !order.iter().any(|chosen| chosen.eq_ignore_ascii_case(candidate))
                && edges.iter().any(|(a, b)| {
                    (a.eq_ignore_ascii_case(candidate) && order.iter().any(|c| b.eq_ignore_ascii_case(c)))
                        || (b.eq_ignore_ascii_case(candidate) && order.iter().any(|c| a.eq_ignore_ascii_case(c)))
                })
        }).cloned().or_else(|| all_tables.iter().find(|candidate| {
            !order.iter().any(|chosen| chosen.eq_ignore_ascii_case(candidate))
        }).cloned());
        let Some(next) = next else { break };
        order.push(next);
    }
    // Comma joins carry no predicate, so rebuild one spec per
    // non-primary table in the new order (the original specs belong
    // to the original primary).
    let ordered_joins: Vec<JoinSpec> = order.iter().skip(1).map(|name| JoinSpec {
        kind: "CROSS".into(),
        lhs_table: String::new(),
        lhs_col: String::new(),
        rhs_table: name.clone(),
        rhs_col: String::new(),
        on_expr: None,
    }).collect();
    (order, ordered_joins)
}

fn build_projected_base(
    store: &Store, tables: &[String], joins: &[JoinSpec],
    required: Option<&std::collections::HashSet<String>>,
    early: Option<&Expr>,
) -> Result<(Vec<Vec<Value>>, Vec<Column>, Vec<String>), String> {
    let (tables, joins) = reorder_comma_joins(store, tables, joins, early);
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
        // Comma (CROSS) joins carry no ON predicate. Recover an equality
        // probe from top-level WHERE conjuncts (e.g. c_custkey =
        // o_custkey) so the hash index applies instead of a Cartesian
        // materialization. The full WHERE still runs afterwards, so a
        // probe can only restrict candidates, never change semantics.
        let pairs = if pairs.is_empty() && spec.kind == "CROSS" && spec.on_expr.is_none() {
            early.and_then(|where_expr| {
                extract_cross_equality(where_expr, &col_defs, &tabs, &rt.cols, &rhs_name)
                    .map(|pair| vec![pair])
            }).unwrap_or(pairs)
        } else {
            pairs
        };
        let probe = pairs.first().copied().or_else(|| {
            join::equality(spec.on_expr.as_ref()?, &combined_defs, &combined_tabs, left_w)
        });
        let index = probe.and_then(|pair| join::Index::build(&rows, &rt.rows, pair));
        let mut next: Vec<Vec<Value>> = Vec::new();
        let mut right_used = vec![false; rt.rows.len()];
        let mut predicate=spec.on_expr.as_ref().map(sqlmod::PreparedExpr::new);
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
                if let Some(on) = &mut predicate {
                    let ctx = sqlmod::RowCtx::new(&combined_defs, &row, &combined_tabs);
                    if !on.matches(&ctx) { return; }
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
        // Prune with the full WHERE as soon as every referenced table
        // is joined (bind fails while any reference is still pending),
        // instead of carrying unfiltered intermediates forward.
        if let Some(w) = early {
            let schema = sqlmod::RowCtx::new(&col_defs, &[], &tabs);
            if let Some(test) = filter::Filter::bind(w, &schema, false) {
                rows.retain(|row| test.matches(row));
            }
        }
    }
    Ok((rows, col_defs, tabs))
}

/// Expand `*` / `T.*` select items into concrete qualified column refs and
/// collect the output column names.
fn expand_select(cols: &[String], exprs: &[Expr], col_defs: &[Column], tabs: &[String]) -> Result<(Vec<String>, Vec<Expr>), String> {
    let mut out_cols = Vec::new();
    let mut out_exprs = Vec::new();
    for (i, c) in cols.iter().enumerate() {
        // A quoted "*" or a star-shaped output alias is one expression.
        let wildcard = exprs.get(i).is_none_or(|e| matches!(e, Expr::Col(name) if name == c));
        if wildcard && (c == "*" || c.ends_with(".*")) {
            let owner = c.strip_suffix(".*");
            let before = out_cols.len();
            for (j, col) in col_defs.iter().enumerate() {
                let table = tabs.get(j).map(String::as_str).unwrap_or_default();
                if owner.is_some_and(|t| !table.eq_ignore_ascii_case(t)) { continue; }
                out_cols.push(col.name.clone());
                let name = sqlmod::column_ref::quote(Some(table), &col.name);
                out_exprs.push(Expr::Col(name));
            }
            if owner.is_some() && out_cols.len() == before {
                return Err(format!("ORA-00904: invalid identifier: {c}"));
            }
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

/// True when an expression mentions the ROWNUM pseudo-column, whose
/// value depends on scan position (so it must not be pushed early).
fn contains_rownum(expr: &Expr) -> bool {
    match expr {
        Expr::Col(name) => name.eq_ignore_ascii_case("ROWNUM"),
        Expr::Bin { left, right, .. } => contains_rownum(left) || contains_rownum(right),
        Expr::Un { inner, .. } => contains_rownum(inner),
        Expr::Call { args, .. } => args.iter().any(contains_rownum),
        Expr::Case { base, whens, else_ } => base.as_ref().is_some_and(|b| contains_rownum(b))
            || whens.iter().any(|(w, r)| contains_rownum(w) || contains_rownum(r))
            || else_.as_ref().is_some_and(|e| contains_rownum(e)),
        Expr::Cast { expr, .. } => contains_rownum(expr),
        Expr::In { expr, list, .. } => contains_rownum(expr) || list.iter().any(contains_rownum),
        Expr::Like { expr, pattern, escape, .. } => contains_rownum(expr) || contains_rownum(pattern)
            || escape.as_ref().is_some_and(|e| contains_rownum(e)),
        Expr::Between { expr, lo, hi, .. } => contains_rownum(expr) || contains_rownum(lo) || contains_rownum(hi),
        Expr::IsNull { expr, .. } => contains_rownum(expr),
        Expr::DistinctFrom { left, right, .. } => contains_rownum(left) || contains_rownum(right),
        Expr::QuantifiedValues { left, .. } => contains_rownum(left),
        Expr::Quantified { left, .. } => contains_rownum(left),
        _ => false,
    }
}

/// True when an expression contains a subquery node (scalar, IN, EXISTS,
/// or quantified) that may reference outer query columns.
fn contains_subquery_node(expr: &Expr) -> bool {
    match expr {
        Expr::Subquery(_) | Expr::InSubquery { .. } | Expr::Exists(_)
        | Expr::Quantified { .. } => true,
        Expr::Bin { left, right, .. } => contains_subquery_node(left) || contains_subquery_node(right),
        Expr::Un { inner, .. } => contains_subquery_node(inner),
        Expr::Call { args, .. } => args.iter().any(contains_subquery_node),
        Expr::Case { base, whens, else_ } => base.as_ref().is_some_and(|b| contains_subquery_node(b))
            || whens.iter().any(|(w, r)| contains_subquery_node(w) || contains_subquery_node(r))
            || else_.as_ref().is_some_and(|e| contains_subquery_node(e)),
        Expr::Cast { expr, .. } => contains_subquery_node(expr),
        Expr::In { expr, list, .. } => contains_subquery_node(expr) || list.iter().any(contains_subquery_node),
        Expr::Like { expr, pattern, escape, .. } => contains_subquery_node(expr) || contains_subquery_node(pattern)
            || escape.as_ref().is_some_and(|e| contains_subquery_node(e)),
        Expr::Between { expr, lo, hi, .. } => contains_subquery_node(expr) || contains_subquery_node(lo) || contains_subquery_node(hi),
        Expr::IsNull { expr, .. } => contains_subquery_node(expr),
        Expr::DistinctFrom { left, right, .. } => contains_subquery_node(left) || contains_subquery_node(right),
        Expr::QuantifiedValues { left, .. } => contains_subquery_node(left),
        _ => false,
    }
}

/// Resolve subqueries in `expr` for one outer row: qualified references
/// into the outer row are substituted with literals inside each
/// subquery before it executes, then the existing (uncorrelated)
/// resolver folds the result. Unqualified outer references are not
/// substituted (inner scope wins); TPC-H correlates by qualified name.
fn resolve_subqueries_row(expr: &Expr, store: &mut Store, outer: &sqlmod::RowCtx) -> Result<Expr, String> {
    resolve_subqueries(&decorrelate_expr(expr, store, outer)?, store)
}

thread_local! {
    static CORRELATED_INDEXES: std::cell::RefCell<std::collections::HashMap<String, (Vec<Column>, std::collections::HashMap<String, Vec<usize>>)>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Indexed fast path for single-table correlated subqueries
/// (`EXISTS`, `IN`, scalar) whose correlation is equality on inner
/// columns. Builds a hash index over the inner table once (cached,
/// cleared on any non-read statement) and probes per outer row
/// instead of rescanning the inner table. Returns the inner column
/// definitions, candidate row indices, residual conjuncts, and the
/// table name, or None when the shape does not qualify.
fn indexed_candidates(
    query: &Statement,
    store: &Store,
    outer: &sqlmod::RowCtx,
) -> Option<(Vec<Column>, Vec<usize>, Vec<Expr>, String)> {
    let Statement::Select { tables, joins, where_expr, group_by, having, order, limit, distinct, derived, connect_by, pivot, model_rules, .. } = query else {
        return None;
    };
    if tables.len() != 1 || !joins.is_empty() || !derived.is_empty() || !group_by.is_empty()
        || having.is_some() || !order.is_empty() || limit.is_some() || *distinct
        || connect_by.is_some() || pivot.is_some() || !model_rules.is_empty() {
        return None;
    }
    let table_name = &tables[0];
    let table = store.db.table(table_name)?;
    let where_expr = where_expr.as_ref()?;
    let mut conjuncts = Vec::new();
    let mut stack = vec![where_expr];
    while let Some(expr) = stack.pop() {
        if let Expr::Bin { op, left, right } = expr {
            if op == "and" {
                stack.push(left.as_ref());
                stack.push(right.as_ref());
                continue;
            }
        }
        conjuncts.push(expr);
    }
    let matches_inner = |expr: &Expr| -> Option<usize> {
        let Expr::Col(name) = expr else { return None };
        let reference = sqlmod::column_ref::ColumnRef::parse(name);
        let hits: Vec<usize> = table.cols.iter().enumerate()
            .filter(|(_, c)| reference.matches(&c.name)).map(|(i, _)| i).collect();
        (hits.len() == 1).then_some(hits[0])
    };
    let is_outer_col = |expr: &Expr| -> bool {
        let Expr::Col(name) = expr else { return false };
        let reference = sqlmod::column_ref::ColumnRef::parse(name);
        outer.cols.iter().any(|c| reference.matches(&c.name))
            && !table.cols.iter().any(|c| reference.matches(&c.name))
    };
    let mut keys: Vec<(usize, Expr)> = Vec::new();
    let mut residual: Vec<Expr> = Vec::new();
    for conjunct in &conjuncts {
        let Expr::Bin { op, left, right } = conjunct else { return None };
        if op == "=" {
            if let (Some(idx), true) = (matches_inner(left), is_outer_col(right)) {
                keys.push((idx, right.as_ref().clone()));
                continue;
            }
            if let (Some(idx), true) = (matches_inner(right), is_outer_col(left)) {
                keys.push((idx, left.as_ref().clone()));
                continue;
            }
        }
        if conjunct_contains_outer_ref(conjunct, outer, &table.cols) {
            return None;
        }
        residual.push((*conjunct).clone());
    }
    if keys.is_empty() { return None; }
    let cache_key = format!("{}|{}", table_name, keys.iter().map(|(i, _)| i.to_string()).collect::<Vec<_>>().join(","));
    if !CORRELATED_INDEXES.with(|cache| cache.borrow().contains_key(&cache_key)) {
        let mut index: std::collections::HashMap<String, Vec<usize>> = std::collections::HashMap::new();
        for (row_index, row) in table.rows.iter().enumerate() {
            let key_values: Vec<Value> = keys.iter().map(|(idx, _)| row.get(*idx).cloned().unwrap_or(Value::Null)).collect();
            if key_values.iter().any(Value::is_null) { continue; }
            index.entry(format!("{key_values:?}")).or_default().push(row_index);
        }
        CORRELATED_INDEXES.with(|cache| {
            cache.borrow_mut().insert(cache_key.clone(), (table.cols.clone(), index));
        });
    }
    let wanted: Vec<Value> = keys.iter().map(|(_, outer_expr)| sqlmod::eval(outer_expr, outer)).collect();
    if wanted.iter().any(Value::is_null) {
        return Some((table.cols.clone(), Vec::new(), residual, table_name.clone()));
    }
    let (cols, candidates) = CORRELATED_INDEXES.with(|cache| {
        let entry = cache.borrow().get(&cache_key).cloned()?;
        let candidates = entry.1.get(&format!("{wanted:?}")).cloned().unwrap_or_default();
        Some((entry.0, candidates))
    })?;
    Some((cols, candidates, residual, table_name.clone()))
}

fn conjunct_contains_outer_ref(expr: &Expr, outer: &sqlmod::RowCtx, inner_cols: &[Column]) -> bool {
    match expr {
        Expr::Col(name) => {
            let reference = sqlmod::column_ref::ColumnRef::parse(name);
            outer.cols.iter().any(|c| reference.matches(&c.name))
                && !inner_cols.iter().any(|c| reference.matches(&c.name))
        }
        Expr::Bin { left, right, .. } => conjunct_contains_outer_ref(left, outer, inner_cols)
            || conjunct_contains_outer_ref(right, outer, inner_cols),
        Expr::Un { inner, .. } => conjunct_contains_outer_ref(inner, outer, inner_cols),
        Expr::Call { args, .. } => args.iter().any(|a| conjunct_contains_outer_ref(a, outer, inner_cols)),
        Expr::Case { base, whens, else_ } => base.as_ref().is_some_and(|b| conjunct_contains_outer_ref(b, outer, inner_cols))
            || whens.iter().any(|(w, r)| conjunct_contains_outer_ref(w, outer, inner_cols) || conjunct_contains_outer_ref(r, outer, inner_cols))
            || else_.as_ref().is_some_and(|e| conjunct_contains_outer_ref(e, outer, inner_cols)),
        Expr::Cast { expr, .. } => conjunct_contains_outer_ref(expr, outer, inner_cols),
        Expr::In { expr, list, .. } => conjunct_contains_outer_ref(expr, outer, inner_cols)
            || list.iter().any(|a| conjunct_contains_outer_ref(a, outer, inner_cols)),
        Expr::Like { expr, pattern, escape, .. } => conjunct_contains_outer_ref(expr, outer, inner_cols)
            || conjunct_contains_outer_ref(pattern, outer, inner_cols)
            || escape.as_ref().is_some_and(|e| conjunct_contains_outer_ref(e, outer, inner_cols)),
        Expr::Between { expr, lo, hi, .. } => conjunct_contains_outer_ref(expr, outer, inner_cols)
            || conjunct_contains_outer_ref(lo, outer, inner_cols) || conjunct_contains_outer_ref(hi, outer, inner_cols),
        Expr::IsNull { expr, .. } => conjunct_contains_outer_ref(expr, outer, inner_cols),
        Expr::DistinctFrom { left, right, .. } => conjunct_contains_outer_ref(left, outer, inner_cols)
            || conjunct_contains_outer_ref(right, outer, inner_cols),
        _ => false,
    }
}

/// Walk an expression, decorrelating scalar aggregate subqueries where
/// possible and substituting outer references in the rest.
fn decorrelate_expr(expr: &Expr, store: &mut Store, outer: &sqlmod::RowCtx) -> Result<Expr, String> {
    match expr {
        Expr::Subquery(query) => {
            if let Some((cols, candidates, residual, table_name)) = indexed_candidates(query, store, outer) {
                let Statement::Select { select_exprs, .. } = query.as_ref() else { return Ok(expr.clone()) };
                if select_exprs.len() != 1 { return Ok(expr.clone()); }
                let table = store.db.table(&table_name).unwrap();
                let mut found = Vec::new();
                for index in candidates {
                    let row = &table.rows[index];
                    let ctx = sqlmod::RowCtx::new(&cols, row, std::slice::from_ref(&table_name));
                    if residual.iter().all(|c| sqlmod::truthy(sqlmod::eval(c, &ctx))) {
                        found.push(sqlmod::eval(&select_exprs[0], &ctx));
                    }
                }
                return match found.len() {
                    0 => Ok(Expr::Lit(Value::Null)),
                    1 => Ok(Expr::Lit(found.into_iter().next().unwrap())),
                    _ => Err("ORA-01427: single-row subquery returns more than one row".to_string()),
                };
            }
            if let Some(value) = decorrelate_scalar_aggregate(query, store, outer)? {
                return Ok(Expr::Lit(value));
            }
            Ok(Expr::Subquery(Box::new(substitute_outer_in_stmt(query, outer, store))))
        }
        Expr::InSubquery { expr, subquery, negated } => {
            if let Some((cols, candidates, residual, table_name)) = indexed_candidates(subquery, store, outer) {
                let Statement::Select { select_exprs, .. } = subquery.as_ref() else { return Ok(expr.as_ref().clone()) };
                if select_exprs.len() == 1 {
                    let table = store.db.table(&table_name).unwrap();
                    let mut values = Vec::new();
                    for index in candidates {
                        let ctx = sqlmod::RowCtx::new(&cols, &table.rows[index], std::slice::from_ref(&table_name));
                        if residual.iter().all(|c| sqlmod::truthy(sqlmod::eval(c, &ctx))) {
                            values.push(Expr::Lit(sqlmod::eval(&select_exprs[0], &ctx)));
                        }
                    }
                    return Ok(Expr::In { expr: Box::new(decorrelate_expr(expr, store, outer)?), list: values, negated: *negated });
                }
            }
            Ok(Expr::InSubquery {
                expr: Box::new(decorrelate_expr(expr, store, outer)?),
                subquery: Box::new(substitute_outer_in_stmt(subquery, outer, store)),
                negated: *negated,
            })
        }
        Expr::Exists(query) => {
            if let Some((cols, candidates, residual, table_name)) = indexed_candidates(query, store, outer) {
                let table = store.db.table(&table_name).unwrap();
                let found = candidates.iter().any(|index| {
                    let ctx = sqlmod::RowCtx::new(&cols, &table.rows[*index], std::slice::from_ref(&table_name));
                    residual.iter().all(|c| sqlmod::truthy(sqlmod::eval(c, &ctx)))
                });
                return Ok(Expr::Lit(Value::Bool(found)));
            }
            Ok(Expr::Exists(Box::new(substitute_outer_in_stmt(query, outer, store))))
        }
        Expr::Quantified { op, left, subquery, all } => Ok(Expr::Quantified {
            op: op.clone(),
            left: Box::new(decorrelate_expr(left, store, outer)?),
            subquery: Box::new(substitute_outer_in_stmt(subquery, outer, store)),
            all: *all,
        }),
        Expr::Bin { op, left, right } => Ok(Expr::Bin {
            op: op.clone(),
            left: Box::new(decorrelate_expr(left, store, outer)?),
            right: Box::new(decorrelate_expr(right, store, outer)?),
        }),
        Expr::Un { op, inner } => Ok(Expr::Un { op: op.clone(), inner: Box::new(decorrelate_expr(inner, store, outer)?) }),
        Expr::Call { name, args, distinct } => Ok(Expr::Call {
            name: name.clone(),
            args: args.iter().map(|a| decorrelate_expr(a, store, outer)).collect::<Result<Vec<_>, _>>()?,
            distinct: *distinct,
        }),
        Expr::Case { base, whens, else_ } => Ok(Expr::Case {
            base: base.as_ref().map(|b| decorrelate_expr(b, store, outer)).transpose()?.map(Box::new),
            whens: whens.iter().map(|(w, r)| -> Result<(Expr, Expr), String> {
                Ok((decorrelate_expr(w, store, outer)?, decorrelate_expr(r, store, outer)?))
            }).collect::<Result<Vec<_>, _>>()?,
            else_: else_.as_ref().map(|e| decorrelate_expr(e, store, outer)).transpose()?.map(Box::new),
        }),
        Expr::Cast { expr, ty } => Ok(Expr::Cast { expr: Box::new(decorrelate_expr(expr, store, outer)?), ty: ty.clone() }),
        Expr::In { expr, list, negated } => Ok(Expr::In {
            expr: Box::new(decorrelate_expr(expr, store, outer)?),
            list: list.iter().map(|a| decorrelate_expr(a, store, outer)).collect::<Result<Vec<_>, _>>()?,
            negated: *negated,
        }),
        Expr::Like { expr, pattern, escape, negated } => Ok(Expr::Like {
            expr: Box::new(decorrelate_expr(expr, store, outer)?),
            pattern: Box::new(decorrelate_expr(pattern, store, outer)?),
            escape: escape.as_ref().map(|e| decorrelate_expr(e, store, outer)).transpose()?.map(Box::new),
            negated: *negated,
        }),
        Expr::Between { expr, lo, hi, negated } => Ok(Expr::Between {
            expr: Box::new(decorrelate_expr(expr, store, outer)?),
            lo: Box::new(decorrelate_expr(lo, store, outer)?),
            hi: Box::new(decorrelate_expr(hi, store, outer)?),
            negated: *negated,
        }),
        Expr::IsNull { expr, negated } => Ok(Expr::IsNull { expr: Box::new(decorrelate_expr(expr, store, outer)?), negated: *negated }),
        Expr::DistinctFrom { left, right, negated } => Ok(Expr::DistinctFrom {
            left: Box::new(decorrelate_expr(left, store, outer)?),
            right: Box::new(decorrelate_expr(right, store, outer)?),
            negated: *negated,
        }),
        Expr::QuantifiedValues { op, left, values, all } => Ok(Expr::QuantifiedValues {
            op: op.clone(),
            left: Box::new(decorrelate_expr(left, store, outer)?),
            values: values.clone(),
            all: *all,
        }),
        other => Ok(other.clone()),
    }
}

thread_local! {
    static DECORRELATED_GROUPS: std::cell::RefCell<std::collections::HashMap<String, Vec<(Vec<Value>, Value)>>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Drop cached decorrelated aggregate groups after any non-read
/// statement, so later queries re-derive them from current data.
pub(crate) fn clear_decorrelated_groups() {
    DECORRELATED_GROUPS.with(|cache| cache.borrow_mut().clear());
    CORRELATED_INDEXES.with(|cache| cache.borrow_mut().clear());
}

/// Decorrelate a scalar aggregate subquery whose only outer references
/// are equality conjuncts `inner_col = outer_col` (Q2's MIN
/// ps_supplycost). The inner query is rewritten once into a grouped
/// aggregate over the correlated columns, cached, and probed per
/// outer row. Returns None when the shape does not match.
fn decorrelate_scalar_aggregate(
    query: &Statement,
    store: &mut Store,
    outer: &sqlmod::RowCtx,
) -> Result<Option<Value>, String> {
    let Statement::Select { tables, joins, select_exprs, where_expr, group_by, having, order, limit, distinct, derived, .. } = query else {
        return Ok(None);
    };
    if !group_by.is_empty() || having.is_some() || !order.is_empty() || limit.is_some()
        || *distinct || !derived.is_empty() || select_exprs.len() != 1 {
        return Ok(None);
    }
    let Expr::Call { name, args, distinct: agg_distinct } = &select_exprs[0] else {
        return Ok(None);
    };
    if !matches!(name.as_str(), "MIN" | "MAX" | "SUM" | "AVG" | "COUNT") || args.len() != 1 {
        return Ok(None);
    }
    let Some(where_expr) = where_expr else { return Ok(None) };
    let mut conjuncts = Vec::new();
    let mut stack = vec![where_expr];
    while let Some(expr) = stack.pop() {
        if let Expr::Bin { op, left, right } = expr {
            if op == "and" {
                stack.push(left.as_ref());
                stack.push(right.as_ref());
                continue;
            }
        }
        conjuncts.push(expr);
    }
    let inner_tables: Vec<String> = tables.iter().chain(joins.iter().map(|j| &j.rhs_table)).cloned().collect();
    let is_outer_ref = |expr: &Expr| -> bool {
        let Expr::Col(name) = expr else { return false };
        let reference = sqlmod::column_ref::ColumnRef::parse(name);
        if let Some(owner) = reference.owner {
            return outer.tables.iter().any(|t| t.eq_ignore_ascii_case(owner))
                && !inner_tables.iter().any(|t| t.eq_ignore_ascii_case(owner));
        }
        // Unqualified: an outer reference only when the name matches
        // exactly one outer column and no inner table's column
        // (TPC-H names like p_partkey are unique across the join set).
        let outer_hits = outer.cols.iter().filter(|c| reference.matches(&c.name)).count();
        if outer_hits != 1 { return false; }
        !inner_tables.iter().filter_map(|t| store.db.table(t)).any(|definition| {
            definition.cols.iter().any(|c| reference.matches(&c.name))
        })
    };
    let mut keys: Vec<(Expr, Expr)> = Vec::new(); // (inner col, outer col)
    let mut residual: Vec<Expr> = Vec::new();
    for conjunct in conjuncts {
        let Expr::Bin { op, left, right } = conjunct else { return Ok(None) };
        if op == "=" && is_outer_ref(left.as_ref()) && matches!(right.as_ref(), Expr::Col(_)) {
            keys.push((right.as_ref().clone(), left.as_ref().clone()));
        } else if op == "=" && is_outer_ref(right.as_ref()) && matches!(left.as_ref(), Expr::Col(_)) {
            keys.push((left.as_ref().clone(), right.as_ref().clone()));
        } else if contains_subquery_node(conjunct) {
            return Ok(None);
        } else {
            residual.push(conjunct.clone());
        }
    }
    if keys.is_empty() { return Ok(None); }
    // Key by the subquery statement's address: it is stable for the
    // duration of one outer query, so the grouped statement is built
    // and executed once. Cleared on any non-read statement.
    let cache_key = format!("addr:{:p}", query);
    if DECORRELATED_GROUPS.with(|cache| cache.borrow().contains_key(&cache_key)) {
        let wanted: Vec<Value> = keys.iter().map(|(_, outer_expr)| sqlmod::eval(outer_expr, outer)).collect();
        if wanted.iter().any(Value::is_null) { return Ok(Some(Value::Null)); }
        let value = DECORRELATED_GROUPS.with(|cache| {
            let cache = cache.borrow();
            let Some(groups) = cache.get(&cache_key) else { return None };
            groups.binary_search_by(|(key, _)| {
                key.iter().zip(&wanted).map(|(a, b)| sqlmod::cmp_val(a, b)).find(|o| *o != std::cmp::Ordering::Equal).unwrap_or(std::cmp::Ordering::Equal)
            }).ok().map(|index| groups[index].1.clone())
        });
        return Ok(Some(value.unwrap_or(Value::Null)));
    }
    let grouped = Statement::Select {
        tables: tables.clone(),
        joins: joins.clone(),
        cols: keys.iter().enumerate().map(|(i, _)| format!("__KEY_{i}")).chain(std::iter::once("__AGG".to_string())).collect(),
        select_exprs: keys.iter().map(|(inner, _)| inner.clone()).chain(std::iter::once(select_exprs[0].clone())).collect(),
        where_expr: match residual.len() {
            0 => None,
            1 => Some(residual.into_iter().next().unwrap()),
            _ => Some(residual.into_iter().reduce(|a, b| Expr::Bin { op: "and".into(), left: Box::new(a), right: Box::new(b) }).unwrap()),
        },
        group_by: keys.iter().map(|(inner, _)| inner.clone()).collect(),
        having: None,
        order: Vec::new(),
        limit: None,
        distinct: false,
        for_update: false,
        derived: Vec::new(),
        offset: None,
        fetch_with_ties: false,
        grouping_sets: Vec::new(),
        fetch_percent: false,
        sample: None,
        connect_by: None,
        connect_start: None,
        connect_nocycle: false,
        pivot: None,
        model_rules: Vec::new(),
    };
    if !DECORRELATED_GROUPS.with(|cache| cache.borrow().contains_key(&cache_key)) {
        let (_cols, rows) = select_rows(store, &grouped)?;
        let groups: Vec<(Vec<Value>, Value)> = rows.iter().filter_map(|row| {
            let (key, agg) = row.split_at(row.len().checked_sub(1)?);
            Some((key.to_vec(), agg.first()?.clone()))
        }).collect();
        let mut groups = groups;
        groups.sort_by(|(a, _), (b, _)| {
            a.iter().zip(b).map(|(x, y)| sqlmod::cmp_val(x, y)).find(|o| *o != std::cmp::Ordering::Equal).unwrap_or(std::cmp::Ordering::Equal)
        });
        DECORRELATED_GROUPS.with(|cache| { cache.borrow_mut().insert(cache_key.clone(), groups); });
    }
    let wanted: Vec<Value> = keys.iter().map(|(_, outer_expr)| sqlmod::eval(outer_expr, outer)).collect();
    if wanted.iter().any(Value::is_null) { return Ok(Some(Value::Null)); }
    let groups = DECORRELATED_GROUPS.with(|cache| cache.borrow().get(&cache_key).cloned());
    let value = groups.and_then(|groups| groups.into_iter().find(|(key, _)| {
        key.len() == wanted.len() && key.iter().zip(&wanted).all(|(a, b)| sqlmod::cmp_val(a, b).is_eq())
    }).map(|(_, agg)| agg));
    Ok(Some(value.unwrap_or(Value::Null)))
}

fn substitute_outer_in_expr(expr: &Expr, outer: &sqlmod::RowCtx, store: &Store) -> Expr {
    match expr {
        Expr::Subquery(query) => Expr::Subquery(Box::new(substitute_outer_in_stmt(query, outer, store))),
        Expr::InSubquery { expr, subquery, negated } => Expr::InSubquery {
            expr: Box::new(substitute_outer_in_expr(expr, outer, store)),
            subquery: Box::new(substitute_outer_in_stmt(subquery, outer, store)),
            negated: *negated,
        },
        Expr::Exists(query) => Expr::Exists(Box::new(substitute_outer_in_stmt(query, outer, store))),
        Expr::Quantified { op, left, subquery, all } => Expr::Quantified {
            op: op.clone(),
            left: Box::new(substitute_outer_in_expr(left, outer, store)),
            subquery: Box::new(substitute_outer_in_stmt(subquery, outer, store)),
            all: *all,
        },
        Expr::Bin { op, left, right } => Expr::Bin {
            op: op.clone(),
            left: Box::new(substitute_outer_in_expr(left, outer, store)),
            right: Box::new(substitute_outer_in_expr(right, outer, store)),
        },
        Expr::Un { op, inner } => Expr::Un { op: op.clone(), inner: Box::new(substitute_outer_in_expr(inner, outer, store)) },
        Expr::Call { name, args, distinct } => Expr::Call {
            name: name.clone(),
            args: args.iter().map(|a| substitute_outer_in_expr(a, outer, store)).collect(),
            distinct: *distinct,
        },
        Expr::Case { base, whens, else_ } => Expr::Case {
            base: base.as_ref().map(|b| Box::new(substitute_outer_in_expr(b, outer, store))),
            whens: whens.iter().map(|(w, r)| (substitute_outer_in_expr(w, outer, store), substitute_outer_in_expr(r, outer, store))).collect(),
            else_: else_.as_ref().map(|e| Box::new(substitute_outer_in_expr(e, outer, store))),
        },
        Expr::Cast { expr, ty } => Expr::Cast { expr: Box::new(substitute_outer_in_expr(expr, outer, store)), ty: ty.clone() },
        Expr::In { expr, list, negated } => Expr::In {
            expr: Box::new(substitute_outer_in_expr(expr, outer, store)),
            list: list.iter().map(|a| substitute_outer_in_expr(a, outer, store)).collect(),
            negated: *negated,
        },
        Expr::Like { expr, pattern, escape, negated } => Expr::Like {
            expr: Box::new(substitute_outer_in_expr(expr, outer, store)),
            pattern: Box::new(substitute_outer_in_expr(pattern, outer, store)),
            escape: escape.as_ref().map(|e| Box::new(substitute_outer_in_expr(e, outer, store))),
            negated: *negated,
        },
        Expr::Between { expr, lo, hi, negated } => Expr::Between {
            expr: Box::new(substitute_outer_in_expr(expr, outer, store)),
            lo: Box::new(substitute_outer_in_expr(lo, outer, store)),
            hi: Box::new(substitute_outer_in_expr(hi, outer, store)),
            negated: *negated,
        },
        Expr::IsNull { expr, negated } => Expr::IsNull { expr: Box::new(substitute_outer_in_expr(expr, outer, store)), negated: *negated },
        Expr::DistinctFrom { left, right, negated } => Expr::DistinctFrom {
            left: Box::new(substitute_outer_in_expr(left, outer, store)),
            right: Box::new(substitute_outer_in_expr(right, outer, store)),
            negated: *negated,
        },
        Expr::QuantifiedValues { op, left, values, all } => Expr::QuantifiedValues {
            op: op.clone(),
            left: Box::new(substitute_outer_in_expr(left, outer, store)),
            values: values.clone(),
            all: *all,
        },
        other => other.clone(),
    }
}

/// Substitute qualified outer references inside a subquery statement.
/// A reference is substituted only when its owner is an outer table
/// and not shadowed by one of this query's own tables or aliases.
fn substitute_outer_in_stmt(stmt: &Statement, outer: &sqlmod::RowCtx, store: &Store) -> Statement {
    match stmt {
        Statement::Select { tables, joins, cols, select_exprs, where_expr, group_by, having, order, limit, distinct, for_update, derived, offset, fetch_with_ties, grouping_sets, fetch_percent, sample, connect_by, connect_start, connect_nocycle, pivot, model_rules } => {
            let mut shadowed: Vec<String> = tables.clone();
            for join in joins { shadowed.push(join.rhs_table.clone()); }
            for (alias, _, _) in derived { shadowed.push(alias.clone()); }
            let sub = |e: &Expr| substitute_outer_cols(e, outer, &shadowed, store);
            Statement::Select {
                tables: tables.clone(),
                joins: joins.iter().map(|join| JoinSpec {
                    on_expr: join.on_expr.as_ref().map(&sub),
                    ..join.clone()
                }).collect(),
                cols: cols.clone(),
                select_exprs: select_exprs.iter().map(&sub).collect(),
                where_expr: where_expr.as_ref().map(&sub),
                group_by: group_by.iter().map(&sub).collect(),
                having: having.as_ref().map(&sub),
                order: order.clone(),
                limit: *limit,
                distinct: *distinct,
                for_update: *for_update,
                derived: derived.iter().map(|(name, query, columns)| {
                    (name.clone(), Box::new(substitute_outer_in_stmt(query, outer, store)), columns.clone())
                }).collect(),
                offset: *offset,
                fetch_with_ties: *fetch_with_ties,
                grouping_sets: grouping_sets.iter().map(|set| set.iter().map(&sub).collect()).collect(),
                fetch_percent: *fetch_percent,
                sample: *sample,
                connect_by: connect_by.as_ref().map(&sub),
                connect_start: connect_start.as_ref().map(&sub),
                connect_nocycle: *connect_nocycle,
                pivot: pivot.clone(),
                model_rules: model_rules.clone(),
            }
        }
        Statement::Compound { left, op, all, right, order, limit } => Statement::Compound {
            left: Box::new(substitute_outer_in_stmt(left, outer, store)),
            op: op.clone(),
            all: *all,
            right: Box::new(substitute_outer_in_stmt(right, outer, store)),
            order: order.clone(),
            limit: *limit,
        },
        other => other.clone(),
    }
}

fn substitute_outer_cols(expr: &Expr, outer: &sqlmod::RowCtx, shadowed: &[String], store: &Store) -> Expr {
    match expr {
        Expr::Col(name) => {
            let reference = sqlmod::column_ref::ColumnRef::parse(name);
            match reference.owner {
                Some(owner) if !shadowed.iter().any(|t| t.eq_ignore_ascii_case(owner))
                    && outer.tables.iter().any(|t| t.eq_ignore_ascii_case(owner)) => {
                    return outer.lookup(name).map(Expr::Lit).unwrap_or_else(|| expr.clone());
                }
                Some(_) => return expr.clone(),
                // Unqualified: substitute only when the name matches
                // exactly one outer column and no shadowed (inner)
                // table has such a column.
                None => {
                    if outer.cols.iter().filter(|c| reference.matches(&c.name)).count() != 1 {
                        return expr.clone();
                    }
                    if shadowed.iter().filter_map(|t| store.db.table(t)).any(|definition| {
                        definition.cols.iter().any(|c| reference.matches(&c.name))
                    }) {
                        return expr.clone();
                    }
                    return outer.lookup(name).map(Expr::Lit).unwrap_or_else(|| expr.clone());
                }
            }
        }
        Expr::Bin { op, left, right } => Expr::Bin {
            op: op.clone(),
            left: Box::new(substitute_outer_cols(left, outer, shadowed, store)),
            right: Box::new(substitute_outer_cols(right, outer, shadowed, store)),
        },
        Expr::Un { op, inner } => Expr::Un { op: op.clone(), inner: Box::new(substitute_outer_cols(inner, outer, shadowed, store)) },
        Expr::Call { name, args, distinct } => Expr::Call {
            name: name.clone(),
            args: args.iter().map(|a| substitute_outer_cols(a, outer, shadowed, store)).collect(),
            distinct: *distinct,
        },
        Expr::Case { base, whens, else_ } => Expr::Case {
            base: base.as_ref().map(|b| Box::new(substitute_outer_cols(b, outer, shadowed, store))),
            whens: whens.iter().map(|(w, r)| (substitute_outer_cols(w, outer, shadowed, store), substitute_outer_cols(r, outer, shadowed, store))).collect(),
            else_: else_.as_ref().map(|e| Box::new(substitute_outer_cols(e, outer, shadowed, store))),
        },
        Expr::Cast { expr, ty } => Expr::Cast { expr: Box::new(substitute_outer_cols(expr, outer, shadowed, store)), ty: ty.clone() },
        Expr::In { expr, list, negated } => Expr::In {
            expr: Box::new(substitute_outer_cols(expr, outer, shadowed, store)),
            list: list.iter().map(|a| substitute_outer_cols(a, outer, shadowed, store)).collect(),
            negated: *negated,
        },
        Expr::Like { expr, pattern, escape, negated } => Expr::Like {
            expr: Box::new(substitute_outer_cols(expr, outer, shadowed, store)),
            pattern: Box::new(substitute_outer_cols(pattern, outer, shadowed, store)),
            escape: escape.as_ref().map(|e| Box::new(substitute_outer_cols(e, outer, shadowed, store))),
            negated: *negated,
        },
        Expr::Between { expr, lo, hi, negated } => Expr::Between {
            expr: Box::new(substitute_outer_cols(expr, outer, shadowed, store)),
            lo: Box::new(substitute_outer_cols(lo, outer, shadowed, store)),
            hi: Box::new(substitute_outer_cols(hi, outer, shadowed, store)),
            negated: *negated,
        },
        Expr::IsNull { expr, negated } => Expr::IsNull { expr: Box::new(substitute_outer_cols(expr, outer, shadowed, store)), negated: *negated },
        Expr::DistinctFrom { left, right, negated } => Expr::DistinctFrom {
            left: Box::new(substitute_outer_cols(left, outer, shadowed, store)),
            right: Box::new(substitute_outer_cols(right, outer, shadowed, store)),
            negated: *negated,
        },
        Expr::Subquery(query) => Expr::Subquery(Box::new(substitute_outer_in_stmt(query, outer, store))),
        Expr::InSubquery { expr, subquery, negated } => Expr::InSubquery {
            expr: Box::new(substitute_outer_cols(expr, outer, shadowed, store)),
            subquery: Box::new(substitute_outer_in_stmt(subquery, outer, store)),
            negated: *negated,
        },
        Expr::Exists(query) => Expr::Exists(Box::new(substitute_outer_in_stmt(query, outer, store))),
        Expr::Quantified { op, left, subquery, all } => Expr::Quantified {
            op: op.clone(),
            left: Box::new(substitute_outer_cols(left, outer, shadowed, store)),
            subquery: Box::new(substitute_outer_in_stmt(subquery, outer, store)),
            all: *all,
        },
        Expr::QuantifiedValues { op, left, values, all } => Expr::QuantifiedValues {
            op: op.clone(),
            left: Box::new(substitute_outer_cols(left, outer, shadowed, store)),
            values: values.clone(),
            all: *all,
        },
        Expr::Prior(inner) => Expr::Prior(Box::new(substitute_outer_cols(inner, outer, shadowed, store))),
        other => other.clone(),
    }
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
    let mut partition: Vec<_> = partition_by.iter().map(sqlmod::PreparedExpr::new).collect();
    let mut order: Vec<_> = order_by.iter().map(|(e,_)| sqlmod::PreparedExpr::new(e)).collect();
    let mut sort_keys: Vec<Vec<Value>> = Vec::with_capacity(rows.len());
    let mut partitions: Vec<(Vec<Value>, Vec<usize>)> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let ctx=sqlmod::RowCtx::new(col_defs,r,tabs);
        let key:Vec<_>=partition.iter_mut().map(|e|e.evaluate(&ctx)).collect();
        sort_keys.push(order.iter_mut().map(|e|e.evaluate(&ctx)).collect());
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
            for (slot, (_, asc)) in order_by.iter().enumerate() {
                let o = sqlmod::cmp_val(&sort_keys[a][slot], &sort_keys[b][slot]);
                let o = if *asc { o } else { o.reverse() };
                if o != std::cmp::Ordering::Equal { return o; }
            }
            std::cmp::Ordering::Equal
        });
        match func.as_str() {
            "ROW_NUMBER" => {
                for (pos, &i) in sorted.iter().enumerate() { out[i] = Value::Int(pos as i64 + 1); }
            }
            "RANK" | "DENSE_RANK" => {
                let mut rank = 0i64;
                let mut prev: Option<Vec<Value>> = None;
                for (pos, &i) in sorted.iter().enumerate() {
                    let k = sort_keys[i].clone();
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

mod analytic;
use analytic::{hierarchical_rows,window_projection};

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
    if let Statement::Select { cols, .. } = stmt {
        if let Some(plan) = direct::Plan::bind(stmt, store) {
            return plan.execute(store).map(|rows| (cols.clone(), rows));
        }
    }
    general_rows(store, stmt)
}

fn general_rows(
    store: &mut Store,
    stmt: &Statement,
) -> Result<(Vec<String>, Vec<Vec<Value>>), String> {
    match stmt {
        Statement::Select { tables, joins, cols, select_exprs, where_expr, group_by, having, order, limit, distinct, for_update, derived, offset, fetch_with_ties, grouping_sets, fetch_percent, sample, connect_by, connect_start, connect_nocycle, pivot, model_rules } => {
            let _ = for_update; // parsed; row locking is out of scope for the clone
            let mut local = scope::materialize(store, derived, tables, joins)?;
            let store = local.as_mut().unwrap_or(store);
                // Correlated subqueries must be resolved per outer row;
                // leave the WHERE unresolved until rows are materialized.
                let correlated_where = where_expr.as_ref().is_some_and(contains_subquery_node);
                let where_expr = match where_expr {
                    Some(w) if !correlated_where => Some(resolve_subqueries(w, store)?),
                    other => other.clone(),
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
                            .chain(group_by.iter()).chain(having.iter())).map(|mut names| {
                            for (key, _, _) in order {
                                let column = sqlmod::column_ref::ColumnRef::parse(key);
                                names.insert(column.name.to_ascii_uppercase());
                            }
                            names
                        })
                    } else { None };
                    let early = where_expr.as_ref().filter(|_| sample.is_none()
                        && joins.iter().all(|join| join.kind == "INNER" || join.kind == "CROSS")
                        && !where_expr.as_ref().is_some_and(|w| contains_rownum(w)));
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
                // Correlated WHERE: resolve each row's subqueries against
                // that row, then drop the WHERE so the pipeline does not
                // re-apply the unresolved expression.
                let where_expr = if correlated_where {
                    if resident {
                        let name = tables.first().cloned().unwrap_or_default();
                        rows = store.db.table(&name).map(|t| t.rows.clone()).unwrap_or_default();
                    }
                    if let Some(w) = &where_expr {
                        let mut kept = Vec::with_capacity(rows.len());
                        for row in rows {
                            let ctx = sqlmod::RowCtx::new(&col_defs, &row, &tabs);
                            let resolved = resolve_subqueries_row(w, store, &ctx)?;
                            if sqlmod::truthy(sqlmod::eval(&resolved, &ctx)) {
                                kept.push(row);
                            }
                        }
                        rows = kept;
                    }
                    None
                } else {
                    where_expr
                };
                if let Some(cond) = connect_by {
                    let cond = resolve_subqueries(cond, store)?;
                    let start = match connect_start { Some(s_) => Some(resolve_subqueries(s_, store)?), None => None };
                    let traversed = hierarchical_rows(&rows, &col_defs, &tabs, &cond, start.as_ref(), *connect_nocycle)?;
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
                let grouping = group_by.iter().chain(resolved_grouping_sets.iter().flatten());
                let ordering = ordering::Materialized::bind(
                    order, &out_cols, &mut proj, &sqlmod::RowCtx::new(&col_defs, &[], &tabs),
                    *distinct, need_group.then_some(grouping),
                )?;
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
                    let projected = window_projection(&proj, &filtered, &col_defs, &tabs);
                    let mut post = Vec::new();
                    let mut seed = new_op(OpKind::Seed);
                    seed.rows = projected;
                    post.push(seed);
                    if *distinct { post.push(new_op(OpKind::Distinct)); }
                    let rows = ordering.execute(store, &mut post, *limit, *offset, *fetch_with_ties, *fetch_percent);
                    return Ok((out_cols, rows));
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
            let mut model_rows = ordering.execute(store, &mut ops, *limit, *offset, *fetch_with_ties, *fetch_percent);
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
        }
        Statement::Compound { .. } | Statement::QueryTail { .. } => compound::execute(store,stmt),
        Statement::Error(msg) => Err(msg.clone()),
        _ => Err("ORA-00900: invalid SQL statement".to_string()),
    }
}

pub fn execute_select(store: &mut Store, stmt: &Statement) -> String {
    if let Some(mut plan) = direct::Plan::bind(stmt, store) {
        // Match prepared batch projection. Only typed consumers need owned cells.
        let mut text = ReplyText::new(store.reply_limit);
        return match plan.reply_into(store, &mut Vec::new(), &mut text) {
            Ok(()) => text.finish(),
            Err(error) => error,
        };
    }
    match general_rows(store, stmt) {
        Ok((cols, rows)) => format_bounded(&cols, &rows, store.reply_limit),
        Err(e) => e,
    }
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
            st.load().unwrap();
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
