use oracle_rust::{sql::run_sql_with, store::Store};

fn fixture() -> Store {
    let mut db = Store::memory();
    run_sql_with(
        "CREATE TABLE t (k NUMBER PRIMARY KEY, v VARCHAR2(10))",
        &mut db,
    );
    run_sql_with(
        "INSERT INTO t VALUES (1,'first'),(2,'second'),(3,'third')",
        &mut db,
    );
    db
}

#[test]
fn update_keeps_unaffected_storage_and_rejects_partial_writes() {
    let mut db = fixture();
    let ptrs = |db: &Store| {
        db.db
            .table("t")
            .unwrap()
            .rows
            .iter()
            .map(|r| r.as_ptr())
            .collect::<Vec<_>>()
    };
    let original = ptrs(&db);
    assert!(run_sql_with("UPDATE t SET v='edited' WHERE k=2", &mut db).starts_with("1 row"));
    let after = ptrs(&db);
    assert_eq!(original[0], after[0]);
    assert_eq!(original[2], after[2]);
    let before = run_sql_with("SELECT * FROM t", &mut db);
    for sql in [
        "UPDATE t SET k=8",
        "INSERT INTO t VALUES (4,'x'),(4,'y')",
        "INSERT INTO t SELECT k,v FROM t",
    ] {
        assert!(run_sql_with(sql, &mut db).contains("ORA-00001"), "{sql}");
        assert_eq!(before, run_sql_with("SELECT * FROM t", &mut db));
    }
}

#[test]
fn scans_keep_rownum_null_and_group_semantics() {
    let mut db = fixture();
    assert!(run_sql_with("INSERT INTO t VALUES (4,NULL) RETURNING k", &mut db).contains("4"));
    for (sql, expected) in [
        (
            "SELECT ROWNUM,v FROM t WHERE k=2",
            "2.000000000000000 | second",
        ),
        ("SELECT COUNT(*) FROM t WHERE k>4", "\n0\n"),
        ("SELECT COUNT(*) FROM t WHERE v IS NOT NULL", "\n3\n"),
        ("SELECT COUNT(*) FROM t", "\n4\n"),
        ("SELECT COUNT(v) FROM t", "\n3\n"),
        ("SELECT v FROM t WHERE v='third'", "\nthird\n"),
        ("SELECT k FROM t WHERE k=2 AND k<4", "1 rows selected."),
        (
            "SELECT v FROM t WHERE k<3 ORDER BY v DESC LIMIT 1",
            "\nsecond\n",
        ),
        ("SELECT v,COUNT(*) FROM t GROUP BY v", "4 rows selected."),
    ] {
        let out = run_sql_with(sql, &mut db);
        assert!(out.contains(expected), "{sql}: {out}");
    }
}

#[test]
fn one_prepared_predicate_handles_numeric_null_and_text_rows() {
    let mut db = Store::memory();
    run_sql_with("CREATE TABLE mix (k NUMBER, v VARCHAR2(5))", &mut db);
    run_sql_with(
        "INSERT INTO mix VALUES (0,'a'),(NULL,'b'),('1','c'),(1,'d')",
        &mut db,
    );
    for sql in [
        "SELECT v FROM mix WHERE k=1",
        "SELECT v FROM mix WHERE k=1 ORDER BY v",
    ] {
        let out = run_sql_with(sql, &mut db);
        assert_eq!(out.lines().skip(2).collect::<Vec<_>>(), ["c", "d"]);
    }
    assert!(run_sql_with("DELETE FROM mix WHERE k=1", &mut db).starts_with("2 rows"));
    assert_eq!(db.db.table("mix").unwrap().rows.len(), 2);
}

#[test]
fn indexed_candidates_survive_writes_and_never_escape_their_snapshot() {
    use oracle_rust::sql::ast::Value;
    let mut db = Store::memory();
    run_sql_with("create table t(id int, v int)", &mut db);
    let rows = (0..300)
        .map(|i| format!("({i},{i})"))
        .collect::<Vec<_>>()
        .join(",");
    run_sql_with(&format!("insert into t values {rows}"), &mut db);
    let lookup = |db: &mut Store| run_sql_with("select rownum, v from t where id=42", db);
    let original = lookup(&mut db);
    assert!(original.contains("43.000000000000000 | 42."), "{original}");
    db.begin();
    run_sql_with("update t set v=v+1 where id=42", &mut db);
    assert!(lookup(&mut db).contains(" | 43."));
    run_sql_with("insert into t values(42,77)", &mut db);
    assert!(lookup(&mut db).contains("301.000000000000000 | 77."));
    run_sql_with("update t set id=7 where id=42", &mut db);
    assert!(lookup(&mut db).starts_with("0 rows"));
    db.rollback().unwrap();
    assert_eq!(lookup(&mut db), original);
    db.db.table_mut("t").unwrap().rows[42][0] = Value::Int(91);
    assert!(lookup(&mut db).starts_with("0 rows"));
    run_sql_with("insert into t values('42',123)", &mut db);
    assert!(lookup(&mut db).contains(" | 123."));
    run_sql_with("delete from t where id=42", &mut db);
    assert!(lookup(&mut db).starts_with("0 rows"));
    run_sql_with("drop table t", &mut db);
    run_sql_with("create table t(v int,id int)", &mut db);
    run_sql_with("insert into t values(77,42)", &mut db);
    assert!(lookup(&mut db).contains(" | 77."));
}

#[test]
fn membership_and_fused_expressions_preserve_sql_semantics() {
    let mut db = fixture();
    let list = (1..=128)
        .map(|i| (i * 2).to_string())
        .collect::<Vec<_>>()
        .join(",");
    for (test, expected) in [
        ("2", "true"),
        ("3", "NULL"),
        ("NULL", "NULL"),
        ("'2'", "true"),
    ] {
        let sql = format!("select {test} in ({list},NULL) as result from dual");
        let out = run_sql_with(&sql, &mut db);
        assert_eq!(out.lines().nth(2), Some(expected), "{out}");
    }
    let out = run_sql_with(
        &format!("select k from t where k not in ({list},NULL)"),
        &mut db,
    );
    assert!(out.starts_with("0 rows"), "{out}");
    let out = run_sql_with(
        "select count(*), sum(k), min(k), max(k), avg(k) from t where k>99",
        &mut db,
    );
    assert!(out.contains("0 | NULL | NULL | NULL | NULL"), "{out}");
    let out = run_sql_with(
        "select k, count(*), sum(k) from t where k>99 group by k",
        &mut db,
    );
    assert!(out.starts_with("0 rows"), "{out}");
    run_sql_with("create sequence seq start with 11", &mut db);
    let out = run_sql_with("select sum(seq.nextval), sum(seq.nextval) from t", &mut db);
    assert!(out.contains("36 | 45"), "{out}");
}

#[test]
fn unchanged_primary_key_does_not_exempt_other_constraints() {
    let mut db = Store::memory();
    let ddl =
        "create table t(id number, a number, b number, primary key(id), unique(a,b), check(b>0))";
    assert!(!run_sql_with(ddl, &mut db).starts_with("ORA-"));
    let data = (0..80)
        .map(|i| format!("({i},1,{})", i + 1))
        .collect::<Vec<_>>()
        .join(",");
    let insert = format!("insert into t values {data}");
    assert_eq!(run_sql_with(&insert, &mut db), "80 rows inserted");
    let original = run_sql_with("select * from t", &mut db);
    for (sql, error) in [
        ("update t set b=1 where id=2", "ORA-00001"),
        ("update t set id=100 where id>75", "ORA-00001"),
        ("update t set b=0 where id=2", "ORA-02290"),
        ("update t set id=null where id=2", "ORA-01400"),
        ("insert into t values(80,2,3),(80,2,4)", "ORA-00001"),
    ] {
        assert!(run_sql_with(sql, &mut db).starts_with(error), "{sql}");
        assert_eq!(run_sql_with("select * from t", &mut db), original);
    }
    assert_eq!(run_sql_with("update t set a=2", &mut db), "80 rows updated");
}

#[test]
fn singleton_key_edits_keep_required_columns_checks_and_references() {
    let mut store = Store::memory();
    for sql in [
        "create table parent(x int, y int, primary key(x,y))",
        "insert into parent values(1,2)",
        "create table customer(id int primary key)",
        "insert into customer values(5)",
        "create table child(id int primary key, pid int references customer(id), qty int check(qty>0))",
        "insert into child values(1,5,4)",
    ] {
        assert!(!run_sql_with(sql, &mut store).starts_with("ORA-"), "{sql}");
    }
    let original = run_sql_with("select * from parent", &mut store);
    let child = run_sql_with("select * from child", &mut store);
    store.begin();
    assert_eq!(
        run_sql_with("update parent set x=y,y=x", &mut store),
        "1 row updated"
    );
    let swapped = run_sql_with("select * from parent", &mut store);
    assert_eq!(
        swapped,
        "1 rows selected.\nX | Y\n2.000000000000000 | 1.000000000000000\n"
    );
    for (sql, expected) in [
        ("update parent set x=1,y=null", "ORA-01400"),
        ("update child set qty=0", "ORA-02290"),
        ("update child set pid=10", "ORA-02291"),
    ] {
        assert!(run_sql_with(sql, &mut store).starts_with(expected), "{sql}");
        assert_eq!(run_sql_with("select * from parent", &mut store), swapped);
        assert_eq!(run_sql_with("select * from child", &mut store), child);
    }
    store.rollback().unwrap();
    assert_eq!(run_sql_with("select * from parent", &mut store), original);
}
