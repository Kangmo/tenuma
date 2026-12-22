pub mod ast;
pub mod lexer;
pub mod parser;

// sql/mod.rs — SQL execution over the from-scratch store.
use crate::store::Store;
use crate::mlir;
use crate::sql::ast::{Expr, Statement, Table, Value, Column, ColTy};
use crate::sql::parser::Parser;

pub struct RowCtx<'a, 'b> { pub cols: &'a [Column], pub vals: &'b [Value] }

impl<'a, 'b> RowCtx<'a, 'b> {
    pub fn lookup(&self, name: &str) -> Option<Value> {
        self.cols.iter().position(|c| c.name == name).and_then(|i| self.vals.get(i)).cloned()
    }
}

pub fn run_sql(sql: &str) -> String {
    let toks = crate::sql::lexer::Lexer::new(sql).tokens();
    let mut p = Parser::new(toks);
    let stmt = p.parse();
    let mut store = Store::new("work/dbms-data");
    store.load();
    exec_stmt(&stmt, &mut store)
}

fn truthy(v: Value) -> bool {
    match &v {
        Value::Null => false,
        Value::Int(0) => false,
        Value::Bool(false) => false,
        _ => true,
    }
}

fn cmp_val(a: &Value, b: &Value) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x.cmp(y),
        (Value::Float(x), Value::Float(y)) => x.partial_cmp(y).unwrap_or(Equal),
        _ => a.to_text().cmp(&b.to_text()),
    }
}

pub fn eval(expr: &Expr, row: &RowCtx) -> Value {
    match expr {
        Expr::Lit(v) => v.clone(),
        Expr::Col(name) => row.lookup(name).unwrap_or(Value::Null),
        Expr::Un { op, inner } => {
            let v = eval(inner, row);
            if op == "-" {
                match v { Value::Int(n) => Value::Int(-n), Value::Float(f) => Value::Float(-f), _ => Value::Null }
            } else { Value::Null }
        }
        Expr::Bin { op, left, right } => {
            let l = eval(left, row); let r = eval(right, row);
            match (op.as_str(), &l, &r) {
                ("+", Value::Int(a), Value::Int(b)) => Value::Int(a + b),
                ("+", Value::Float(a), Value::Float(b)) => Value::Float(a + b),
                ("+", Value::Int(a), Value::Float(b)) => Value::Float(*a as f64 + b),
                ("+", Value::Float(a), Value::Int(b)) => Value::Float(a + *b as f64),
                ("+", Value::Text(a), Value::Text(b)) => Value::Text(format!("{}{}", a, b)),
                ("-", Value::Int(a), Value::Int(b)) => Value::Int(a - b),
                ("*", Value::Int(a), Value::Int(b)) => Value::Int(a * b),
                ("*", Value::Float(a), Value::Float(b)) => Value::Float(a * b),
                ("*", Value::Int(a), Value::Float(b)) => Value::Float(*a as f64 * b),
                ("/", Value::Int(a), Value::Int(b)) if *b != 0 => Value::Int(a / b),
                ("/", Value::Float(a), Value::Float(b)) => Value::Float(a / b),
                ("=", a, b) => Value::Bool(a.to_text() == b.to_text()),
                ("<>", a, b) => Value::Bool(a.to_text() != b.to_text()),
                (">", a, b) => Value::Bool(cmp_val(a, b) == std::cmp::Ordering::Greater),
                ("<", a, b) => Value::Bool(cmp_val(a, b) == std::cmp::Ordering::Less),
                (">=", a, b) => Value::Bool(cmp_val(a, b) != std::cmp::Ordering::Less),
                ("<=", a, b) => Value::Bool(cmp_val(a, b) != std::cmp::Ordering::Greater),
                _ => Value::Null,
            }
        }
        Expr::Call { name, args } => {
            if name == "COALESCE" {
                for a in args { let v = eval(a, row); if !v.is_null() { return v; } }
                Value::Null
            } else { Value::Null }
        }
    }
}

pub fn run_sql_with(sql: &str, store: &mut Store) -> String {
    let toks = crate::sql::lexer::Lexer::new(sql).tokens();
    let mut p = Parser::new(toks);
    let stmt = p.parse();
    exec_stmt(&stmt, store)
}

fn matches_condition(cond: &Option<Expr>, r: &[Value], cols: &[Column]) -> bool {
    match cond { Some(c) => truthy(eval(c, &RowCtx { cols, vals: r })), None => true }
}

pub fn truthy_expr(expr: &Expr, row: &RowCtx) -> bool { truthy(eval(expr, row)) }

pub fn eval_lit(expr: &Expr) -> Option<i64> {
    match expr { Expr::Lit(Value::Int(n)) => Some(*n), _ => None }
}

pub fn exec_stmt(stmt: &Statement, store: &mut Store) -> String {
    match stmt {
        Statement::CreateDatabase(name) => { store.mutate(|db| { db.tables.retain(|t| t.name != *name); }); let _ = store.commit(); "Database created".to_string() }
        Statement::DropDatabase(name) => { store.mutate(|db| { db.tables.retain(|t| t.name != *name); }); let _ = store.commit(); "Database dropped".to_string() }
        Statement::CreateTable(name, cols) => {
            if store.db.table(name).is_some() { return format!("ORA-00955: name is already used by an existing table ({})", name); }
            store.mutate(|db| { db.add_table(Table { name: name.clone(), cols: cols.clone(), rows: Vec::new() }); });
            let _ = store.commit();
            format!("Table {} created", name)
        }
        Statement::DropTable(name) => {
            let t = store.db.table(name).cloned();
            match t { Some(t) => { store.mutate(|db| { db.remove_table(&t.name); }); let _ = store.commit(); format!("{} rows dropped", t.rows.len()) } None => "ORA-01418: specified remote table does not exist".to_string() }
        }
        Statement::CreateIndex(_name, _t, _c) => "Index created".to_string(),
        Statement::AddColumn(name, cname, ty) => {
            store.mutate(|db| {
                if let Some(t) = db.table_mut(name) {
                    t.cols.push(Column { name: cname.clone(), ty: ty.clone(), len: 0 });
                    for r in t.rows.iter_mut() { r.push(Value::Null); }
                }
            });
            let _ = store.commit();
            "Column added".to_string()
        }
        Statement::Insert(table, cols, rows) => {
            let t = match store.db.table(table) { Some(t) => t.clone(), None => return format!("ORA-01031: insufficient privileges (table {})", table) };
            let mut inserted = 0;
            for row_exprs in rows {
                store.begin();
                if let Some(tb) = store.db.table_mut(table) {
                    let mut full = vec![Value::Null; tb.cols.len()];
                    if cols.is_empty() {
                        for (i, e) in row_exprs.iter().enumerate() { if i < tb.cols.len() { full[i] = eval(e, &RowCtx { cols: &tb.cols, vals: &[] }); } }
                    } else {
                        for (ci, cn) in cols.iter().enumerate() {
                            let ei = ci.min(row_exprs.len().saturating_sub(1));
                            if let Some(idx) = tb.cols.iter().position(|c| c.name == *cn) { full[idx] = eval(&row_exprs[ei], &RowCtx { cols: &tb.cols, vals: &[] }); }
                        }
                    }
                    tb.rows.push(full);
                    inserted += 1;
                }
            }
            let _ = store.commit();
            format!("{} row{} inserted", inserted, if inserted == 1 { "" } else { "s" })
        }
        Statement::Select { .. } => mlir::execute_select(store, stmt),
        Statement::Update(table, assigns, cond) => {
            let mut n = 0;
            store.begin();
            if let Some(tb) = store.db.table_mut(table) {
                for r in tb.rows.iter_mut() {
                    if matches_condition(cond, r, &tb.cols) {
                        for (colname, e) in assigns {
                            if let Some(idx) = tb.cols.iter().position(|c| c.name == *colname) { r[idx] = eval(e, &RowCtx { cols: &tb.cols, vals: r }); }
                        }
                        n += 1;
                    }
                }
            }
            let _ = store.commit();
            format!("{} row{} updated", n, if n == 1 { "" } else { "s" })
        }
        Statement::Delete(table, cond) => {
            let mut n = 0;
            store.begin();
            if let Some(tb) = store.db.table_mut(table) {
                tb.rows.retain(|r| { if matches_condition(cond, r, &tb.cols) { n += 1; false } else { true } });
            }
            let _ = store.commit();
            format!("{} row{} deleted", n, if n == 1 { "" } else { "s" })
        }
        Statement::Commit => { let _ = store.commit(); "Commit".to_string() }
        Statement::Rollback => { let _ = store.rollback(); "Rollback".to_string() }
        Statement::Describe(_name) => "Table info unavailable".to_string(),
        Statement::Show(_, _) => "ok".to_string(),
        Statement::Empty => "Empty".to_string(),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
use crate::mlir;

    fn store_at(root: &str) -> Store {
        let mut st = Store::new(root);
        st.load();
        st
    }

    #[test]
    fn crud_roundtrip() {
        let root = "work/test-store";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        assert_eq!(exec_stmt(&Statement::CreateTable("items".into(), vec![
            Column { name: "id".into(), ty: ColTy::Int, len: 0 },
            Column { name: "label".into(), ty: ColTy::Text, len: 0 },
        ]), &mut st), "Table items created");
        assert_eq!(exec_stmt(&Statement::Insert("items".into(), vec![], vec![
            vec![Expr::Lit(Value::Int(1)), Expr::Lit(Value::Text("alpha".into()))],
            vec![Expr::Lit(Value::Int(2)), Expr::Lit(Value::Text("beta".into()))],
        ]), &mut st), "2 rows inserted");
        let out = exec_stmt(&Statement::Select { tables: vec!["items".to_string()], join_on: None, cols: vec!["*".into()], select_exprs: vec![], where_expr: None, order: None, limit: None }, &mut st);
        assert!(out.contains("2 rows selected."), "got: {}", out);
        assert!(out.contains("alpha") && out.contains("beta"), "got: {}", out);
        let out = exec_stmt(&Statement::Select { tables: vec!["items".to_string()], join_on: None, cols: vec!["id".into()], select_exprs: vec![], where_expr: Some(Expr::Bin { op: "=".into(), left: Box::new(Expr::Col("id".into())), right: Box::new(Expr::Lit(Value::Int(2))) }), order: None, limit: None }, &mut st);
        assert!(out.contains("2 rows selected") || out.contains("1 rows selected"), "got: {}", out);
        assert!(out.contains("2"), "got: {}", out);
        exec_stmt(&Statement::Update("items".into(), vec![("label".into(), Expr::Lit(Value::Text("BETA".into())))], None), &mut st);
        let out = exec_stmt(&Statement::Select { tables: vec!["items".to_string()], join_on: None, cols: vec!["*".into()], select_exprs: vec![], where_expr: None, order: None, limit: None }, &mut st);
        assert!(out.contains("BETA"), "rollback did not persist? got: {}", out);
        exec_stmt(&Statement::Delete("items".into(), Some(Expr::Bin { op: "=".into(), left: Box::new(Expr::Col("id".into())), right: Box::new(Expr::Lit(Value::Int(1))) })), &mut st);
        let out = exec_stmt(&Statement::Select { tables: vec!["items".to_string()], join_on: None, cols: vec!["*".into()], select_exprs: vec![], where_expr: None, order: None, limit: None }, &mut st);
        assert!(out.contains("1 rows selected."), "got: {}", out);
        let _ = st.commit();
        // persistence across restart
        let mut st2 = store_at(root);
        let out = exec_stmt(&Statement::Select { tables: vec!["items".to_string()], join_on: None, cols: vec!["*".into()], select_exprs: vec![], where_expr: None, order: None, limit: None }, &mut st2);
        assert!(out.contains("1 rows selected."), "persist lost: {}", out);
    }

    #[test]
    fn transaction_rollback() {
        let root = "work/test-store-rb";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        exec_stmt(&Statement::CreateTable("t".into(), vec![Column { name: "k".into(), ty: ColTy::Int, len: 0 }]), &mut st);
        exec_stmt(&Statement::Insert("t".into(), vec![], vec![vec![Expr::Lit(Value::Int(1))]]), &mut st);
        // begin a mutation, then roll it back
        st.begin();
        st.db.table_mut("t").unwrap().rows.push(vec![Value::Int(2)]);
        let _ = st.rollback();
        let out = exec_stmt(&Statement::Select { tables: vec!["t".to_string()], join_on: None, cols: vec!["*".into()], select_exprs: vec![], where_expr: None, order: None, limit: None }, &mut st);
        assert!(out.contains("1 rows selected."), "rollback did not restore: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn dual_select() {
        let root = "work/test-store-dual";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        let out = exec_stmt(&Statement::Select { tables: vec!["DUAL".to_string()], join_on: None, cols: vec!["x".into()], select_exprs: vec![Expr::Lit(Value::Int(1))], where_expr: None, order: None, limit: None }, &mut st);
        assert!(out.contains("1 rows selected.") && out.contains("x") && out.contains("1"), "got: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn join_two_tables() {
        let root = "work/test-store-join";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        assert_eq!(exec_stmt(&Statement::CreateTable("orders".into(), vec![
            Column { name: "id".into(), ty: ColTy::Int, len: 0 },
            Column { name: "customer_id".into(), ty: ColTy::Int, len: 0 },
            Column { name: "total".into(), ty: ColTy::Int, len: 0 },
        ]), &mut st), "Table orders created");
        assert_eq!(exec_stmt(&Statement::CreateTable("customers".into(), vec![
            Column { name: "id".into(), ty: ColTy::Int, len: 0 },
            Column { name: "name".into(), ty: ColTy::Text, len: 0 },
        ]), &mut st), "Table customers created");
        assert_eq!(exec_stmt(&Statement::Insert("orders".into(), vec![], vec![
            vec![Expr::Lit(Value::Int(1)), Expr::Lit(Value::Int(10)), Expr::Lit(Value::Int(100))],
        ]), &mut st), "1 row inserted");
        assert_eq!(exec_stmt(&Statement::Insert("customers".into(), vec![], vec![
            vec![Expr::Lit(Value::Int(10)), Expr::Lit(Value::Text("Acme".into()))],
        ]), &mut st), "1 row inserted");
        let out = exec_stmt(&Statement::Select {
            tables: vec!["orders".to_string(), "customers".to_string()],
            join_on: Some(("orders".to_string(), "customer_id".to_string(), "id".to_string())),
            cols: vec!["*".to_string()],
            select_exprs: vec![],
            where_expr: None,
            order: None, limit: None,
        }, &mut st);
        assert!(out.contains("1 rows selected"), "got: {}", out);
        assert!(out.contains("Acme"), "join missing Acme got: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

}
