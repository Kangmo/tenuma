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
