// mlir.rs — a from-scratch MLIR-style execution IR for the SQL engine.
// Ops are dataflow stages (Scan -> Filter -> Project -> Sort -> Limit) that run over the
// from-scratch store; the executor is hand-written Rust (no MLIR runtime dependency) but
// mirrors the MLIR dialect-and-executor model: SQL is lowered to ops, optimized implicitly,
// and executed over typed Value rows.

use crate::sql as sqlmod;
use crate::sql::ast::{Expr, Statement, Value};
use crate::store::Store;

#[derive(Debug, Clone, PartialEq)]
pub enum OpKind { Scan, Filter, Project, Sort, Limit, Const }

#[derive(Debug, Clone)]
pub struct Op {
    pub kind: OpKind,
    pub table: String,
    pub cols: Vec<String>,
    pub condition: Option<Expr>,
    pub exprs: Vec<Expr>,
    pub rows: Vec<Vec<Value>>,
    pub order: Option<(usize, bool)>,
    pub col_defs: Vec<crate::sql::ast::Column>,
}

pub struct RunResult { pub rows: Vec<Vec<Value>> }

pub fn execute_ops(store: &mut Store, ops: &mut Vec<Op>) -> RunResult {
    let mut current: Vec<Vec<Value>> = Vec::new();
    for mut op in ops.drain(..) {
        match op.kind {
            OpKind::Scan => {
                if let Some(t) = store.db.table(&op.table) {
                    if !op.rows.is_empty() {
                        current = op.rows.clone();
                    } else {
                        current = t.rows.clone();
                    }
                    op.cols = t.cols.iter().map(|c| c.name.clone()).collect();
                    op.col_defs = t.cols.clone();
                } else if op.table.eq_ignore_ascii_case("DUAL") {
                    current = if op.rows.is_empty() { vec![vec![Value::Int(1)]] } else { op.rows.clone() };
                } else {
                    current = op.rows.clone();
                }
            }
            OpKind::Const => {
                if let Some(e) = op.exprs.first() {
                    let ctx = sqlmod::RowCtx { cols: &[], vals: &[] };
                    let v = sqlmod::eval(e, &ctx);
                    current = vec![vec![Value::Text(op.table.clone()), v]];
                }
            }
            OpKind::Filter => {
                let mut kept = Vec::new();
                for r in &current {
                    let ctx = sqlmod::RowCtx { cols: &op.col_defs, vals: r };
                    if op.condition.as_ref().map_or(true, |c| sqlmod::truthy_expr(c, &ctx)) {
                        kept.push(r.clone());
                    }
                }
                current = kept;
            }
            OpKind::Project => {
                let mut out = Vec::new();
                for r in &current {
                    let ctx = sqlmod::RowCtx { cols: &op.col_defs, vals: r };
                    let mut row = Vec::new();
                    for e in &op.exprs {
                        row.push(sqlmod::eval(e, &ctx));
                    }
                    out.push(row);
                }
                current = out;
            }
            OpKind::Sort => {
                if let Some((idx, asc)) = op.order {
                    let mut s = current.clone();
                    s.sort_by(|a, b| {
                        let ord = cmp_v(&a.get(idx).cloned().unwrap_or(Value::Null), &b.get(idx).cloned().unwrap_or(Value::Null));
                        if asc { ord } else { ord.reverse() }
                    });
                    current = s;
                }
            }
            OpKind::Limit => {
                if let Some(n) = op.exprs.first().and_then(sqlmod::eval_lit) {
                    current.truncate(n as usize);
                }
            }
        }
    }
    RunResult { rows: current }
}

fn cmp_v(a: &Value, b: &Value) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x.cmp(y),
        _ => a.to_text().cmp(&b.to_text()),
    }
}

pub fn execute_select(store: &mut Store, stmt: &Statement) -> String {
    let (tables, cols, select_exprs, where_expr, order, limit, join_on) = match stmt {
        Statement::Select { tables, join_on, cols, select_exprs, where_expr, order, limit } => {
            (tables.clone(), cols.clone(), select_exprs.clone(), where_expr.clone(), order.clone(), limit.clone(), join_on.clone())
        }
        _ => return "Unexpected statement".to_string(),
    };
    // Multi-table join: combine primary rows with join_on condition
    let primary = tables.get(0).cloned().unwrap_or_else(|| "DUAL".to_string());
    let primary_rows = store.db.table(&primary).map(|t| t.rows.clone()).unwrap_or_default();
    let mut combined: Vec<Vec<Value>> = primary_rows;
    for tname in tables.iter().skip(1) {
        let trows = store.db.table(tname).map(|t| t.rows.clone()).unwrap_or_default();
        let jc = join_on.clone();
        let mut next: Vec<Vec<Value>> = Vec::new();
        for prow in &combined {
            for trow in &trows {
                let mut row = prow.clone();
                for v in trow.iter() { row.push(v.clone()); }
                let eq = jc.as_ref().map(|(jt, jl, jr)| {
                    let pcols = store.db.table(&primary).map(|t| t.cols.iter().map(|c| c.name.clone()).collect::<Vec<_>>()).unwrap_or_default();
                    let tcols = store.db.table(tname).map(|t| t.cols.iter().map(|c| c.name.clone()).collect::<Vec<_>>()).unwrap_or_default();
                    let pv = pcols.iter().position(|n| n == jl);
                    let jv = tcols.iter().position(|n| n == jr);
                    match (pv, jv) { (Some(a), Some(b)) => prow[a].to_text() == trow[b].to_text(), _ => false }
                }).unwrap_or(true);
                if eq { next.push(row); }
            }
        }
        combined = next;
    }
    let table = primary;
    let mut ops: Vec<Op> = Vec::new();

    let mut ops: Vec<Op> = Vec::new();
    ops.push(Op { kind: OpKind::Scan, table: table.clone(), cols: vec![], condition: None, exprs: vec![], rows: combined.clone(), order: None, col_defs: vec![] });
    let table_cols: Vec<crate::sql::ast::Column> = store.db.table(&table).map(|t| t.cols.clone()).unwrap_or_default();
    let mut out_cols: Vec<String> = if cols.iter().any(|c| c == "*") {
        let mut v: Vec<String> = Vec::new();
        for t in &tables { if let Some(tc) = store.db.table(t) { v.extend(tc.cols.iter().map(|c| c.name.clone())); } }
        v
    } else { cols.clone() };
    let col_defs = table_cols.clone();
    if let Some(w) = where_expr {
        ops.push(Op { kind: OpKind::Filter, table: table.clone(), cols: out_cols.clone(), condition: Some(w.clone()), exprs: vec![], rows: vec![], order: None, col_defs: col_defs.clone() });
    }
    if !select_exprs.is_empty() {
        let exprs: Vec<Expr> = select_exprs.iter().cloned().collect();
        ops.push(Op { kind: OpKind::Project, table: table.clone(), cols: out_cols.clone(), condition: None, exprs, rows: vec![], order: None, col_defs: col_defs.clone() });
    }
    let mut s = Op { kind: OpKind::Sort, table: table.clone(), cols: out_cols.clone(), condition: None, exprs: vec![], rows: vec![], order: order.map(|(c, asc)| (c.parse::<usize>().unwrap_or(0), asc)), col_defs: col_defs.clone() };
    s.cols = out_cols.clone();
    ops.push(s);
    if let Some(l) = limit {
        ops.push(Op { kind: OpKind::Limit, table: table.clone(), cols: out_cols.clone(), condition: None, exprs: vec![Expr::Lit(Value::Int(l))], rows: vec![], order: None, col_defs: vec![] });
    }
    let result = execute_ops(store, &mut ops);
    let mut out = String::new();
    out.push_str(&format!("{} rows selected.\n", result.rows.len()));
    if !result.rows.is_empty() {
        out.push_str(&out_cols.join(" | "));
        out.push('\n');
        for r in &result.rows {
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
}
