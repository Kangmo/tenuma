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

use crate::sql as sqlmod;
use crate::sql::ast::{Column, ColTy, Expr, JoinSpec, Statement, Table, Value};
use crate::store::Store;

#[derive(Debug, Clone, PartialEq)]
pub enum OpKind { Scan, Filter, Project, GroupBy, Distinct, Sort, Limit, Const }

#[derive(Debug, Clone)]
pub struct Op {
    pub kind: OpKind,
    pub table: String,
    pub cols: Vec<String>,
    pub condition: Option<Expr>,
    pub exprs: Vec<Expr>,
    pub group_keys: Vec<Expr>,
    pub rows: Vec<Vec<Value>>,
    pub order: Vec<(usize, bool)>,
    pub col_defs: Vec<Column>,
    /// Owning table per column of `col_defs` (parallel vec; empty = unqualified).
    pub tables: Vec<String>,
}

fn new_op(kind: OpKind) -> Op {
    Op { kind, table: String::new(), cols: vec![], condition: None, exprs: vec![], group_keys: vec![], rows: vec![], order: vec![], col_defs: vec![], tables: vec![] }
}

pub struct RunResult { pub rows: Vec<Vec<Value>> }

pub fn execute_ops(store: &mut Store, ops: &mut Vec<Op>) -> RunResult {
    let mut current: Vec<Vec<Value>> = Vec::new();
    let mut col_defs: Vec<Column> = Vec::new();
    let mut tables: Vec<String> = Vec::new();
    for mut op in ops.drain(..) {
        match op.kind {
            OpKind::Scan => {
                if !op.rows.is_empty() {
                    // Base rows precomputed by build_base (scan + joins).
                    current = op.rows.clone();
                    col_defs = op.col_defs.clone();
                    tables = op.tables.clone();
                } else if op.table.eq_ignore_ascii_case("DUAL") {
                    current = vec![vec![Value::Text("X".into())]];
                    col_defs = vec![Column { name: "DUMMY".into(), ty: ColTy::Text, len: 1 }];
                    tables = vec!["DUAL".into()];
                } else if let Some(t) = store.db.table(&op.table) {
                    current = t.rows.clone();
                    col_defs = t.cols.clone();
                    tables = vec![op.table.clone(); t.cols.len()];
                } else {
                    current = vec![];
                }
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
                for r in &current {
                    let ctx = sqlmod::RowCtx::new(&col_defs, r, &tables);
                    if op.condition.as_ref().map_or(true, |c| sqlmod::truthy_expr(c, &ctx)) {
                        kept.push(r.clone());
                    }
                }
                current = kept;
            }
            OpKind::Project => {
                current = current.iter().map(|r| {
                    let ctx = sqlmod::RowCtx::new(&col_defs, r, &tables);
                    op.exprs.iter().map(|e| sqlmod::eval(e, &ctx)).collect()
                }).collect();
            }
            OpKind::GroupBy => {
                let mut groups: Vec<(Vec<Value>, Vec<Vec<Value>>)> = Vec::new();
                for r in &current {
                    let key: Vec<Value> = op.group_keys.iter()
                        .map(|k| sqlmod::eval(k, &sqlmod::RowCtx::new(&col_defs, r, &tables)))
                        .collect();
                    match groups.iter().position(|(gk, _)| {
                        gk.len() == key.len() && gk.iter().zip(key.iter()).all(|(a, b)| a.to_text() == b.to_text())
                    }) {
                        Some(pi) => groups[pi].1.push(r.clone()),
                        None => groups.push((key, vec![r.clone()])),
                    }
                }
                // Bare aggregate over zero rows still yields one group
                // (Oracle: SELECT COUNT(*) FROM empty_table -> one row, 0).
                if op.group_keys.is_empty() && groups.is_empty() { groups.push((vec![], vec![])); }
                let mut out = Vec::new();
                for (_, grows) in &groups {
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
                    for (idx, asc) in &op.order {
                        let av = a.get(*idx).cloned().unwrap_or(Value::Null);
                        let bv = b.get(*idx).cloned().unwrap_or(Value::Null);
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
fn build_base(store: &Store, tables: &[String], joins: &[JoinSpec]) -> Result<(Vec<Vec<Value>>, Vec<Column>, Vec<String>), String> {
    let primary = tables.first().cloned().unwrap_or_else(|| "DUAL".to_string());
    let (mut rows, mut col_defs, mut tabs): (Vec<Vec<Value>>, Vec<Column>, Vec<String>) =
        if primary.eq_ignore_ascii_case("DUAL") && joins.is_empty() {
            (vec![vec![Value::Text("X".into())]],
             vec![Column { name: "DUMMY".into(), ty: ColTy::Text, len: 1 }],
             vec!["DUAL".into()])
        } else {
            match store.db.table(&primary) {
                Some(t) => (t.rows.clone(), t.cols.clone(), vec![primary.clone(); t.cols.len()]),
                None => return Err(format!("ORA-00942: table or view does not exist ({})", primary)),
            }
        };
    for spec in joins {
        let rhs_name = spec.rhs_table.clone();
        let rt = store.db.table(&rhs_name)
            .ok_or_else(|| format!("ORA-00942: table or view does not exist ({})", rhs_name))?;
        let left_w = col_defs.len();
        let lhs_idx = if spec.lhs_col.is_empty() { None } else { Some(resolve_col(&col_defs, &tabs, &spec.lhs_table, &spec.lhs_col)?) };
        let rhs_idx = if spec.rhs_col.is_empty() { None } else {
            Some(rt.cols.iter().position(|c| c.name.eq_ignore_ascii_case(&spec.rhs_col))
                .ok_or_else(|| format!("ORA-00904: invalid identifier: {}", spec.rhs_col))?)
        };
        let mut next: Vec<Vec<Value>> = Vec::new();
        let mut right_used = vec![false; rt.rows.len()];
        for lrow in &rows {
            let mut matched = false;
            for (ri, rrow) in rt.rows.iter().enumerate() {
                let ok = match (lhs_idx, rhs_idx) {
                    (Some(a), Some(b)) => match (lrow.get(a), rrow.get(b)) {
                        // NULL never joins (Oracle: NULL = NULL is UNKNOWN).
                        (Some(x), Some(y)) => x.to_text() == y.to_text(),
                        _ => false,
                    },
                    _ => true, // CROSS / no usable condition
                };
                if ok {
                    let mut row = lrow.clone();
                    row.extend(rrow.iter().cloned());
                    next.push(row);
                    matched = true;
                    right_used[ri] = true;
                }
            }
            if !matched && (spec.kind == "LEFT" || spec.kind == "FULL") {
                let mut row = lrow.clone();
                row.extend(std::iter::repeat(Value::Null).take(rt.cols.len()));
                next.push(row);
            }
        }
        if spec.kind == "RIGHT" || spec.kind == "FULL" {
            for (ri, rrow) in rt.rows.iter().enumerate() {
                if !right_used[ri] {
                    let mut row = vec![Value::Null; left_w];
                    row.extend(rrow.iter().cloned());
                    next.push(row);
                }
            }
        }
        rows = next;
        col_defs.extend(rt.cols.iter().cloned());
        tabs.extend(std::iter::repeat(rhs_name).take(rt.cols.len()));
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
        Expr::Bin { op, left, right } => Ok(Expr::Bin {
            op: op.clone(),
            left: Box::new(resolve_subqueries(left, store)?),
            right: Box::new(resolve_subqueries(right, store)?),
        }),
        Expr::Un { op, inner } => Ok(Expr::Un { op: op.clone(), inner: Box::new(resolve_subqueries(inner, store)?) }),
        Expr::Call { name, args } => Ok(Expr::Call {
            name: name.clone(),
            args: args.iter().map(|a| resolve_subqueries(a, store)).collect::<Result<Vec<_>, _>>()?,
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

pub fn select_rows(store: &mut Store, stmt: &Statement) -> Result<(Vec<String>, Vec<Vec<Value>>), String> {
    match stmt {
        Statement::Select { tables, joins, cols, select_exprs, where_expr, group_by, having, order, limit, distinct, for_update, derived } => {
            let _ = for_update; // parsed; row locking is out of scope for the clone
            // Materialize derived tables / CTEs in definition order, then run
            // the query; materialized tables are removed on every exit path.
            let mut materialized: Vec<String> = Vec::new();
            let result = (|| -> Result<(Vec<String>, Vec<Vec<Value>>), String> {
                for (name, query) in derived {
                    let (dcols, drows) = select_rows(store, query)?;
                    let dcol_defs: Vec<Column> = dcols.iter().map(|c| {
                        let ty = drows.iter().find_map(|r| r.first().and_then(|v| match v { Value::Int(_) => Some(ColTy::Int), Value::Float(_) => Some(ColTy::Float), _ => None })).unwrap_or(ColTy::Text);
                        Column { name: c.clone(), ty, len: 0 }
                    }).collect();
                    store.db.tables.retain(|t| !t.name.eq_ignore_ascii_case(name));
                    store.db.tables.push(crate::sql::ast::Table { name: name.clone(), cols: dcol_defs, rows: drows });
                    materialized.push(name.clone());
                }
                let where_expr = match where_expr {
                    Some(w) => Some(resolve_subqueries(w, store)?),
                    None => None,
                };
                let (rows, col_defs, tabs) = build_base(store, tables, joins)?;
                let (out_cols, proj_raw) = expand_select(cols, select_exprs, &col_defs, &tabs)?;
                let mut proj = Vec::with_capacity(proj_raw.len());
                for e in proj_raw { proj.push(resolve_subqueries(&e, store)?); }
                let mut resolved_group_by = Vec::with_capacity(group_by.len());
                for g in group_by { resolved_group_by.push(resolve_subqueries(g, store)?); }
                let group_by = resolved_group_by;
                let having = match having {
                    Some(h) => Some(resolve_subqueries(h, store)?),
                    None => None,
                };
                let need_group = !group_by.is_empty() || having.is_some() || proj.iter().any(sqlmod::has_agg);
            let mut ops = Vec::new();
            let mut scan = new_op(OpKind::Scan);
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
            let mut order_idx = Vec::new();
            for (key, asc) in order {
                let idx = if let Ok(n) = key.parse::<usize>() {
                    if n == 0 { return Err(format!("ORA-00904: invalid identifier: {}", key)); }
                    n - 1
                } else {
                    out_cols.iter().position(|c| c.eq_ignore_ascii_case(key))
                        .ok_or_else(|| format!("ORA-00904: invalid identifier: {}", key))?
                };
                if idx >= out_cols.len() { return Err(format!("ORA-00904: invalid identifier: {}", key)); }
                order_idx.push((idx, *asc));
            }
            if !order_idx.is_empty() {
                let mut s = new_op(OpKind::Sort);
                s.order = order_idx;
                ops.push(s);
            }
            if let Some(n) = limit {
                if *n >= 0 {
                    let mut l = new_op(OpKind::Limit);
                    l.exprs = vec![Expr::Lit(Value::Int(*n))];
                    ops.push(l);
                }
            }
            let res = execute_ops(store, &mut ops);
            Ok((out_cols, res.rows))
            })();
            for name in &materialized {
                store.db.tables.retain(|t| !t.name.eq_ignore_ascii_case(name));
            }
            result
        }
        Statement::Compound { op, all, left, right } => {
            let (lc, lr) = select_rows(store, left)?;
            let (rc, rr) = select_rows(store, right)?;
            if lc.len() != rc.len() { return Err("ORA-01789: Query has wrong number of result columns".to_string()); }
            Ok((lc, sqlmod::combine_sets(op, *all, lr, rr)))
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
        use crate::sql::ast::{Statement, Column, ColTy, Value, Expr};

        #[test]
        fn native_join_differential() {
            let cwd = std::env::current_dir().unwrap(); println!("TEST_CWD={:?}", cwd); let _ = std::fs::remove_dir_all("work/test-native-join"); let root = "work/test-native-join";
            let _ = std::fs::remove_dir_all(root);
            let mut st = Store::new(root);
            st.load();
            crate::sql::exec_stmt(&Statement::CreateTable("orders".into(), vec![
                Column { name: "id".into(), ty: ColTy::Int, len: 0 },
                Column { name: "customer_id".into(), ty: ColTy::Int, len: 0 },
                Column { name: "total".into(), ty: ColTy::Int, len: 0 },
            ]), &mut st);
            crate::sql::exec_stmt(&Statement::CreateTable("customers".into(), vec![
                Column { name: "id".into(), ty: ColTy::Int, len: 0 },
                Column { name: "name".into(), ty: ColTy::Text, len: 0 },
            ]), &mut st);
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