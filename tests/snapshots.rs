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
    store.load().unwrap();
    store.save().unwrap();
    assert!(store.root().is_none());
}

#[test]
fn memory_server_seeds_users_without_a_directory() {
    let server = Server::memory(0);
    let store = server.store.lock().unwrap();
    assert!(store.root().is_none());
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

#[test]
fn reference_checks_protect_all_parent_write_paths() {
    let mut store = Store::memory();
    for sql in [
        "create table p(id int primary key, v int)",
        "create table c(id int primary key, pid int references p(id))",
        "insert into p values(5,100),(8,200)",
        "insert into c values(1,5),(2,null)",
        "create table src(k int,repl int)",
        "insert into src values(5,9)",
        "savepoint stable",
    ] {
        assert!(!run_sql_with(sql, &mut store).starts_with("ORA-"), "{sql}");
    }
    let read = "select * from p order by id";
    let original = run_sql_with(read, &mut store);
    for sql in [
        "update p set id=9 where id=5",
        "delete from p where id=5",
        "truncate table p",
        "drop table p",
        "update p set id=src.repl from src where p.id=src.k",
        "delete from p using src where p.id=src.k",
        "merge into p t using src s on (t.id=s.k) when matched then update set id=s.repl",
        "merge into p t using src s on (t.id=s.k) when matched then update set v=1 delete where s.k=5",
    ] {
        let result = run_sql_with(sql, &mut store);
        assert!(result.starts_with("ORA-02291"), "{sql}: {result}");
        assert_eq!(run_sql_with(read, &mut store), original);
    }
    assert_eq!(
        run_sql_with("delete from p where id=8", &mut store),
        "1 row deleted"
    );
    assert_eq!(
        run_sql_with("rollback to stable", &mut store),
        "Rolled back to savepoint STABLE"
    );
    assert_eq!(run_sql_with(read, &mut store), original);
}

#[test]
fn reference_checks_allow_repair_or_rollback_before_publication() {
    let mut store = Store::memory();
    for sql in [
        "create table p(x int,y int,primary key(x,y))",
        "create table c(a int,b int,foreign key(a,b) references p)",
        "insert into p values(1,2)",
        "insert into c values(1,2),(1,null)",
    ] {
        assert!(!run_sql_with(sql, &mut store).starts_with("ORA-"), "{sql}");
    }
    store.begin();
    assert_eq!(
        run_sql_with("update p set y=7", &mut store),
        "1 row updated"
    );
    assert!(store
        .commit()
        .unwrap_err()
        .to_string()
        .starts_with("ORA-02291"));
    assert!(run_sql_with("commit", &mut store).starts_with("ORA-02291"));
    assert_eq!(
        run_sql_with("update c set b=7 where b=2", &mut store),
        "1 row updated"
    );
    assert_eq!(run_sql_with("commit", &mut store), "Commit");
    let committed = run_sql_with("select * from p", &mut store);
    assert!(committed.contains("7.000000000000000"));
    store.begin();
    assert_eq!(run_sql_with("delete from p", &mut store), "1 row deleted");
    assert!(run_sql_with("commit", &mut store).starts_with("ORA-02291"));
    store.rollback().unwrap();
    assert_eq!(run_sql_with("select * from p", &mut store), committed);
}

#[test]
fn reference_bindings_protect_empty_and_nullable_tables() {
    let mut store = Store::memory();
    for sql in [
        "create table p(a int,b int,primary key(a,b))",
        "create table c(x int,y int,foreign key(x,y) references p)",
    ] {
        assert!(run_sql_with(sql, &mut store).contains("created"));
    }
    for sql in [
        "alter table c rename column x to lost",
        "alter table p rename column b to lost",
        "alter table c drop column y",
        "create table bad(i int,foreign key(i,i) references p)",
        "create table bad(i int,foreign key(i) references p)",
        "create table bad(i int,foreign key(i) references p(missing))",
    ] {
        let reply = run_sql_with(sql, &mut store);
        assert!(reply.starts_with("ORA-"), "{sql} returned {reply}");
        assert_eq!(store.db.count(), 2);
    }
    assert_eq!(
        run_sql_with("insert into c values(null,3)", &mut store),
        "1 row inserted"
    );
    assert!(run_sql_with("drop table p", &mut store).starts_with("ORA-02291"));
    assert_eq!(store.db.count(), 2);
}
