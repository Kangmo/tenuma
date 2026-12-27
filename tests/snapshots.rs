use oracle_rust::{net::Server, sql::run_sql_with, store::Store};

#[test]
fn typed_snapshots_share_untouched_tables_and_preserve_constraints() {
    let mut store = Store::memory();
    for sql in [
        "CREATE TABLE t (id NUMBER, PRIMARY KEY (id))",
        "CREATE TABLE untouched (v NUMBER)",
        "INSERT INTO t VALUES (1)",
        "CREATE SYNONYM alias_t FOR t",
    ] {
        assert!(!run_sql_with(sql, &mut store).contains("ORA-"));
    }
    let old = store.db.table("untouched").unwrap() as *const _;
    store.begin();
    run_sql_with("SAVEPOINT keep", &mut store);
    run_sql_with("INSERT INTO t VALUES (2)", &mut store);
    store.savepoint("later");
    assert!(store.rollback_to_savepoint("KEEP"));
    assert!(!store.rollback_to_savepoint("later"));
    assert_eq!(store.db.table("alias_t").unwrap().rows.len(), 1);
    assert!(run_sql_with("INSERT INTO t VALUES (1)", &mut store).contains("ORA-00001"));
    run_sql_with("DELETE FROM t", &mut store);
    store.rollback().unwrap();
    assert_eq!(store.db.table("t").unwrap().rows.len(), 1);
    assert_eq!(old, store.db.table("untouched").unwrap() as *const _);
    store.begin();
    run_sql_with("INSERT INTO t VALUES (2)", &mut store);
    store.commit().unwrap();
    store.rollback().unwrap();
    assert_eq!(store.db.table("t").unwrap().rows.len(), 2);
    store.load();
    store.save().unwrap();
    assert!(store.root.is_none());
}

#[test]
fn memory_server_seeds_users_without_a_directory() {
    let server = Server::memory(0);
    let store = server.store.lock().unwrap();
    assert!(store.root.is_none());
    assert!(oracle_rust::auth::check(&store, "SCOTT", "TIGER").is_ok());
}

#[test]
fn convenience_sql_is_local_to_each_thread() {
    use oracle_rust::sql::run_sql;
    run_sql("CREATE TABLE private_table (n NUMBER)");
    assert!(run_sql("SELECT * FROM private_table").contains("0 rows selected"));
    let fresh = std::thread::spawn(|| run_sql("SELECT * FROM private_table"))
        .join()
        .unwrap();
    assert!(fresh.contains("ORA-00942"));
}

#[test]
fn local_transaction_starts_require_a_complete_command() {
    let mut store = Store::memory();
    run_sql_with("create table t(id int)", &mut store);
    for start in [
        "begin",
        "BEGIN TRANSACTION;",
        "start /* comment */ transaction",
    ] {
        assert_eq!(run_sql_with(start, &mut store), "Begin");
        assert_eq!(
            run_sql_with("insert into t values(1)", &mut store),
            "1 row inserted"
        );
        assert!(run_sql_with(start, &mut store).starts_with("ORA-01453"));
        assert_eq!(run_sql_with("rollback", &mut store), "Rollback");
        assert!(store.db.table("t").unwrap().rows.is_empty());
    }
    assert_eq!(
        run_sql_with("BEGIN NULL; END;", &mut store),
        "PL/SQL procedure successfully completed."
    );
    assert_eq!(run_sql_with("begin", &mut store), "Begin");
}
