use oracle_rust::{
    sql::{
        ast::Statement,
        batch::{Batch, ReplyBuffers},
        lexer::Lexer,
        parser::Parser,
        run_sql_with,
    },
    store::Store,
};

fn parse(sql: &str) -> Statement {
    Parser::new(Lexer::new(sql).tokens()).parse()
}

fn database() -> Store {
    let mut store = Store::memory();
    for name in ["a", "b", "c", "d"] {
        for sql in [
            format!("create table {name}(id int primary key, v int)"),
            format!("insert into {name} values (1,20)"),
        ] {
            assert!(!run_sql_with(&sql, &mut store).contains("ORA-"));
        }
    }
    store
}

#[test]
fn concurrent_workers_keep_statement_order_and_snapshot_boundaries() {
    let sql = [
        "update a set v=v+1 where id=1",
        "insert into b values(2,17)",
        "select v from a where id=1",
        "select count(*) from b where v>0",
        "update c set v=v-3 where id=1",
        "select v from c where id=1",
        "select v from d where id=1",
        "update a set v=v+2 where id=1",
        "select v from a where id=1",
    ];
    let statements = sql.map(parse);
    let mut reference = database();
    let expected = sql.map(|s| run_sql_with(s, &mut reference));
    for workers in [1, 2, 4] {
        let mut store = database();
        store.begin();
        let plan = Batch::prepare(&mut store, &statements, workers).unwrap();
        assert_eq!(plan.workers(), workers);
        assert_eq!(plan.execute().unwrap(), expected);
        assert!(run_sql_with("select v from a", &mut store).contains("23."));
        store.rollback().unwrap();
        assert!(run_sql_with("select v from a", &mut store).contains("20."));
    }
}

#[test]
fn abort_discards_every_workers_changes_and_nonlocal_work_is_rejected() {
    let mut store = database();
    let statements = ["insert into a values(2,10)", "insert into b values(1,5)"].map(parse);
    let err = Batch::prepare(&mut store, &statements, 2)
        .unwrap()
        .execute()
        .unwrap_err();
    assert!(err.contains("ORA-00001"), "{err}");
    assert!(run_sql_with("select * from a", &mut store).starts_with("1 rows"));
    for nonlocal in [
        "commit",
        "select s.nextval from a",
        "select * from a join b on a.id=b.id",
        "select v from a where id in (select id from b)",
        "update b set v=(select v from a)",
    ] {
        assert!(
            Batch::prepare(&mut store, &[parse(nonlocal)], 2).is_err(),
            "{nonlocal}"
        );
    }
    assert!(Batch::prepare(&mut store, &statements, 0).is_err());
    run_sql_with("create table child(id int references a(id))", &mut store);
    assert!(Batch::prepare(&mut store, &statements, 2).is_err());
}

#[test]
fn prebound_programs_read_current_rows_and_keep_private_parameters() {
    let mut store = database();
    let sql = [
        "select v from a where id=1",
        "update a set v=v+2 where id=1",
        "select v from a where id=1",
        "update a set v=v-7 where id=1",
        "select count(*) as n from a where v>17",
        "select v+1 from a where id=1",
        "select v from b where id=2",
        "select v from b where id=1 order by v",
    ];
    let mut reference = database();
    let expected = sql.map(|q| run_sql_with(q, &mut reference));
    let stmts = sql.map(parse);
    let batch = Batch::prepare(&mut store, &stmts, 2).unwrap();
    assert_eq!(batch.prebound_statements(), 7);
    assert_eq!(batch.execute().unwrap(), expected);
}

#[test]
fn batch_keeps_untouched_rows_and_undoes_writes_across_workers() {
    let mut store = database();
    let cell = |store: &Store| store.db.table("a").unwrap().rows[0].as_ptr();
    let before = cell(&store);
    let append = ["insert into a values(2,9)", "insert into b values(2,9)"].map(parse);
    Batch::prepare(&mut store, &append, 2)
        .unwrap()
        .execute()
        .unwrap();
    assert_eq!(cell(&store), before, "copied an untouched row");
    let failed = [
        "update a set v=v+3 where id=1",
        "update a set v=v*2 where id=1",
        "insert into a values(3,11)",
        "update a set v=v+1 where id=3",
        "insert into b values(1,99)",
    ]
    .map(parse);
    let original = run_sql_with("select * from a", &mut store);
    assert!(Batch::prepare(&mut store, &failed, 2)
        .unwrap()
        .execute()
        .is_err());
    assert_eq!(run_sql_with("select * from a", &mut store), original);
    let snapshot = store.db.clone();
    Batch::prepare(&mut store, &failed[..2], 2)
        .unwrap()
        .execute()
        .unwrap();
    assert_eq!(snapshot.table("a").unwrap().rows[0][1].to_text(), "20");
    assert!(run_sql_with("select v from a where id=1", &mut store).contains("46."));
}

#[test]
fn parallel_front_end_preserves_input_order_and_rejects_invalid_limits() {
    use oracle_rust::sql::batch::parse_batch;
    let statements: Vec<_> = (0..131)
        .map(|i| format!("insert into a values({}, {})", i + 2, i * 2))
        .collect();
    let input: Vec<_> = statements.iter().map(String::as_str).collect();
    for n in [1, 2, 4] {
        let mut store = database();
        let parsed = parse_batch(&input, n).unwrap();
        assert_eq!(parsed.len(), input.len());
        Batch::prepare(&mut store, &parsed, n)
            .unwrap()
            .execute()
            .unwrap();
        let table = store.db.table("a").unwrap();
        for (i, row) in table.rows.iter().skip(1).enumerate() {
            assert_eq!(row[0].to_text(), (i + 2).to_string());
            assert_eq!(row[1].to_text(), (i * 2).to_string());
        }
    }
    for n in [0, 65] {
        assert!(parse_batch(&input, n).is_err());
    }
    assert!(parse_batch(&[], 4).is_err());
    assert!(parse_batch(&["select v from a", "select unknown_func(3) from b"], 2).is_err());
}

#[test]
fn expression_templates_keep_parameters_and_schema_local() {
    let mut db = Store::memory();
    for statement in [
        "create table t (id int, v int)",
        "insert into t values(1,20),(2,40),(3,null)",
        "create table u (v int, id int)",
        "insert into u values(7,1),(8,2)",
    ] {
        assert!(!run_sql_with(statement, &mut db).starts_with("ORA-"));
    }
    for workers in [1, 2] {
        let sql = [
            "update t set v=v+2 where id=1",
            "update t set v=v+5 where id=2",
            "select v from t where id=1",
            "select v from t where id=2",
            "select id from t where v>32",
            "select id from t where v>17",
            "update u set v=v+7 where id=2",
            "select v from u where id=2",
        ];
        let mut control = Store::memory();
        control.db = db.db.clone();
        let expected = sql.map(|s| run_sql_with(s, &mut control));
        let statements = sql.map(parse);
        let batch = Batch::prepare(&mut db, &statements, workers).unwrap();
        assert_eq!(batch.reused_expressions(), 6);
        assert_eq!(batch.execute().unwrap(), expected);
    }
    run_sql_with("drop table t", &mut db);
    run_sql_with("create table t (v int, id int)", &mut db);
    run_sql_with("insert into t values (10,1),(null,2),(5,3)", &mut db);
    let sql = [
        "select id from t where v=5 or id=2",
        "select id from t where v=10 or id=3",
        "select id from t where (v+1)*2=12",
        "select id from t where v+1*2=12",
        "select id from t where 20-v>12",
        "select id from t where v-20>12",
        "update t set v=v/0 where id=1",
        "update t set v=v/2 where id=3",
        "update t set v=77 where id=2",
        "update t set v=8.125 where id=3",
        "select v from t where id=2",
        "select v from t where id=3",
    ];
    let mut control = Store::memory();
    control.db = db.db.clone();
    let expected = sql.map(|s| run_sql_with(s, &mut control));
    let statements = sql.map(parse);
    let batch = Batch::prepare(&mut db, &statements, 1).unwrap();
    assert!(batch.reused_expressions() >= 7);
    assert_eq!(batch.execute().unwrap(), expected);
}

#[test]
fn typed_assignments_and_ordered_filters_share_code_without_sharing_values() {
    let input = [
        "create table t(id number, priority number, status varchar2(12))",
        "insert into t values(1,2,null),(2,1,null),(3,3,'old')",
        "create table u(id number, stamp date)",
        "insert into u values(1,null),(2,null)",
    ];
    let sql = [
        "select id,priority from t where priority>=1 and status is null order by priority fetch first 1 rows only",
        "update t set status='확인' where id=2",
        "select id,priority from t where priority>=2 and status is null order by priority fetch first 1 rows only",
        "update t set status='done' where id=1",
        "select id,status from t where id>0 order by id",
        "update u set stamp=date '2026-12-27' where id=1",
        "update u set stamp=date '2026-12-28' where id=2",
        "select id,stamp from u where id>0 order by id",
    ];
    for workers in [1, 2] {
        let mut db = Store::memory();
        for statement in input {
            assert!(!run_sql_with(statement, &mut db).starts_with("ORA-"));
        }
        let mut reference = Store::memory();
        reference.db = db.db.clone();
        let expected = sql.map(|s| run_sql_with(s, &mut reference));
        assert!(expected.iter().all(|s| !s.starts_with("ORA-")));
        assert!(expected[0].contains("2.000000000000000 | 1.000000000000000"));
        assert!(expected[2].contains("1.000000000000000 | 2.000000000000000"));
        assert!(expected[4].contains("확인"));
        assert!(expected[7].contains("2026-12-28"));
        let statements = sql.map(parse);
        let plan = Batch::prepare(&mut db, &statements, workers).unwrap();
        assert_eq!(plan.prebound_statements(), sql.len());
        // Two numeric predicates, two typed assignments and one ordered filter.
        assert_eq!(plan.reused_expressions(), 5);
        assert_eq!(plan.execute().unwrap(), expected);
    }
}

#[test]
fn prepared_literal_inserts_keep_column_order_and_validate_at_execution() {
    let mut store = database();
    let sql = [
        "insert into a(v,id) values(33,2),(null,3)",
        "insert into b(id) values(2)",
        "update a set v=v+1 where id=2",
        "select id,v from a where id>=1 order by id",
        "select id,v from b where id>=1 order by id",
    ];
    let mut reference = database();
    let expected = sql.map(|q| run_sql_with(q, &mut reference));
    let statements = sql.map(parse);
    let plan = Batch::prepare(&mut store, &statements, 2).unwrap();
    assert_eq!(plan.prebound_statements(), statements.len());
    assert_eq!(plan.execute().unwrap(), expected);

    let before = run_sql_with("select * from a", &mut store);
    let bad = [
        "insert into a values(4,10)",
        "insert into b values(3,20),(3,21)",
    ]
    .map(parse);
    let plan = Batch::prepare(&mut store, &bad, 2).unwrap();
    assert_eq!(plan.prebound_statements(), bad.len());
    assert!(plan.execute().unwrap_err().contains("ORA-00001"));
    assert_eq!(run_sql_with("select * from a", &mut store), before);
    assert_eq!(store.db.table("b").unwrap().rows.len(), 2);
}

#[test]
fn strict_preparation_never_executes_or_accepts_unbound_statements() {
    let mut store = database();
    let sql = ["insert into a values(2,40)", "select v+1 from b where id=1"].map(parse);
    assert!(Batch::prepare_executable(&mut store, &sql, 2).is_err());
    assert_eq!(store.db.table("a").unwrap().rows.len(), 1);
    let supported = [
        "insert into a values(2,null)",
        "update a set v=9 where v is null",
        "select v from a where id=2",
        "select count(*) from b where id=1 and v>3",
    ];
    let statements = supported.map(parse);
    drop(Batch::prepare_executable(&mut store, &statements, 2).unwrap());
    assert_eq!(store.db.table("a").unwrap().rows.len(), 1);
    let mut reference = database();
    let expected = supported.map(|s| run_sql_with(s, &mut reference));
    let plan = Batch::prepare_executable(&mut store, &statements, 2).unwrap();
    assert_eq!(plan.execute().unwrap(), expected);
}

#[test]
fn prepared_probes_follow_key_changes_with_duplicate_hits_and_rollback() {
    let mut store = Store::memory();
    let rows = (1..=128)
        .map(|i| format!("({i},{},{})", i % 32, i * 10))
        .collect::<Vec<_>>()
        .join(",");
    for name in ["t", "u"] {
        run_sql_with(
            &format!("create table {name}(id number primary key, grp number, v number)"),
            &mut store,
        );
        assert_eq!(
            run_sql_with(&format!("insert into {name} values {rows}"), &mut store),
            "128 rows inserted"
        );
    }
    let queries = [
        "select id,v from t where grp=17",
        "update t set v=v+1 where grp=17",
        "update u set grp=99 where grp=17",
        "select id,v from t where grp=17",
        "select count(*) from u where grp=17",
        "select id,v from u where grp=99",
    ];
    let statements = queries.map(parse);
    store.begin();
    let result = Batch::prepare_executable(&mut store, &statements, 2)
        .unwrap()
        .execute()
        .unwrap();
    assert_eq!(result[1], "4 rows updated");
    assert_eq!(result[2], "4 rows updated");
    assert!(result[3].contains("1131.000000000000000"));
    assert!(result[4].ends_with("\n0\n"));
    assert_eq!(result[0], result[5]);
    store.rollback().unwrap();
    assert_eq!(run_sql_with(queries[0], &mut store), result[0]);
    assert!(run_sql_with(queries[5], &mut store).starts_with("0 rows"));
}

#[test]
fn native_reply_buffers_preserve_order_layout_and_statement_boundaries() {
    let mut store = Store::memory();
    run_sql_with(
        "create table jobs(id int, p int, label varchar2(60))",
        &mut store,
    );
    let data = "insert into jobs values(71,5,'one'),(7,5,'two'),(18,null,'서울 | x'),(90,8,'a
b'),(25,20,'end')";
    assert_eq!(run_sql_with(data, &mut store), "5 rows inserted");
    let sql = [
        "select label,id,p from jobs where id>0",
        "select label,id,p from jobs where id<0",
        "select label as v,p as score from jobs where p=5 order by score fetch first 1 rows only",
        "select id,label,p from jobs where id>0 order by 3 desc nulls first,1 desc",
        "select label,p from jobs where id>0 order by p asc nulls first fetch first 1 rows only",
        "select count(*) from jobs where id<0",
        "select label from jobs where id=90",
        "select id,id,id,id,id,id,id,id,id,id,id,id,id,id,id,label from jobs where id=7",
        "select label,p from jobs where id>0 order by label fetch first 1 rows only",
    ];
    let statements = sql.map(parse);
    let replies = Batch::prepare_executable(&mut store, &statements, 1)
        .unwrap()
        .execute()
        .unwrap();
    assert_eq!(replies[1], "0 rows selected.\n");
    assert_eq!(
        replies[2],
        "1 rows selected.\nV | SCORE\none | 5.000000000000000\n"
    );
    assert!(replies[3]
        .starts_with("5 rows selected.\nID | LABEL | P\n18.000000000000000 | 서울 | x | NULL\n"));
    assert_eq!(replies[4], "1 rows selected.\nLABEL | P\n서울 | x | NULL\n");
    assert!(replies[5].ends_with("\n0\n"));
    assert_eq!(replies[6], "1 rows selected.\nLABEL\na\nb\n");
    assert_eq!(replies[7].matches("7.000000000000000").count(), 15);
    for (query, reply) in sql.iter().zip(&replies) {
        assert_eq!(reply, &run_sql_with(query, &mut store));
    }
}

#[test]
fn prepared_updates_keep_unassigned_storage_and_undo_mixed_writes() {
    use oracle_rust::sql::ast::Value;
    let mut store = database();
    let ddl = "create table t(id int primary key, grp int, v int not null, label varchar2(24))";
    assert!(run_sql_with(ddl, &mut store).contains("created"));
    let rows = (1..=128)
        .map(|i| format!("({i},{},{},'unchanged')", i % 32, i * 10))
        .collect::<Vec<_>>()
        .join(",");
    let insert = format!("insert into t values {rows}");
    assert_eq!(run_sql_with(&insert, &mut store), "128 rows inserted");
    let buffers = |s: &Store| {
        let row = &s.db.table("t").unwrap().rows[16];
        let Value::Text(label) = &row[3] else {
            panic!("missing text")
        };
        (row.as_ptr(), label.as_ptr())
    };
    let before = buffers(&store);
    let swaps = [
        "select count(*) from t where grp=17",
        "update t set v=grp, grp=v where grp=17",
        "update t set v=v+10, v=v+1 where id=17",
        "select count(*) from t where grp=17",
        "select v,label from t where grp=170",
    ]
    .map(parse);
    let replies = Batch::prepare_executable(&mut store, &swaps, 1)
        .unwrap()
        .execute()
        .unwrap();
    assert_eq!(replies[0], "1 rows selected.\nCOUNT(*)\n4\n");
    assert_eq!(replies[1], "4 rows updated");
    assert_eq!(replies[2], "1 row updated");
    assert_eq!(replies[3], "1 rows selected.\nCOUNT(*)\n0\n");
    assert_eq!(
        replies[4],
        "1 rows selected.\nV | LABEL\n18.000000000000000 | unchanged\n"
    );
    assert_eq!(before, buffers(&store), "replaced untouched row storage");

    let read = "select id,grp,v,label from t order by id";
    let original = run_sql_with(read, &mut store);
    let abort = [
        "update t set v=v+100 where id=17",
        "update t set id=201 where id=17",
        "update t set v=v*2 where id=201",
        "insert into t values(203,2,4,'temporary')",
        "update t set v=v+1 where id=203",
        "insert into b values(1,0)",
    ]
    .map(parse);
    for workers in [1, 2] {
        let error = Batch::prepare_executable(&mut store, &abort, workers)
            .unwrap()
            .execute()
            .unwrap_err();
        assert!(error.starts_with("ORA-00001"), "{error}");
        assert_eq!(run_sql_with(read, &mut store), original);
    }
    let invalid = ["update t set v=v+1", "update t set v=5,v=null where id=128"].map(parse);
    let error = Batch::prepare_executable(&mut store, &invalid, 1)
        .unwrap()
        .execute()
        .unwrap_err();
    assert!(error.starts_with("ORA-01400"), "{error}");
    assert_eq!(run_sql_with(read, &mut store), original);
}

#[test]
fn malformed_update_target_cannot_publish_an_earlier_cell() {
    use oracle_rust::sql::ast::Value;
    let mut store = Store::memory();
    run_sql_with("create table t(id int, qty int)", &mut store);
    let table = store.db.table_mut("t").unwrap();
    table.rows = vec![vec![Value::Int(1), Value::Int(5)], vec![Value::Int(2)]];
    let update = [parse("update t set qty=8")];
    let result = Batch::prepare_executable(&mut store, &update, 1)
        .unwrap()
        .execute();
    let rows = &store.db.table("t").unwrap().rows;
    assert!(matches!(rows[0][1], Value::Int(5)), "partial write");
    assert_eq!(rows[1].len(), 1);
    assert!(result.unwrap_err().starts_with("ORA-00947"));
}

#[test]
fn signed_values_are_fully_prepared_without_writes_or_precision_loss() {
    use oracle_rust::sql::ast::Value;
    let sql = [
        "insert into a(v,id) values(-2,-1),(+5,+2),(-0.0,3),(-1.25e+2,4),(-9007199254740993,5)",
        "insert into b values(-7,+3.5)",
        "select id,v from a where id<6 order by id",
        "select id,v from b where id<8 order by id",
    ];
    let statements = sql.map(parse);
    let mut reference = database();
    let expected = sql.map(|s| run_sql_with(s, &mut reference));
    for workers in [1, 2] {
        let mut store = database();
        drop(Batch::prepare_executable(&mut store, &statements, workers).unwrap());
        for name in ["a", "b"] {
            assert_eq!(store.db.table(name).unwrap().rows.len(), 1);
        }
        let plan = Batch::prepare_executable(&mut store, &statements, workers).unwrap();
        assert_eq!(plan.prebound_statements(), statements.len());
        assert_eq!(plan.execute().unwrap(), expected);
        let rows = &store.db.table("a").unwrap().rows;
        assert!(matches!(rows[1][0], Value::Int(-1)));
        assert!(matches!(rows[1][1], Value::Int(-2)));
        assert!(matches!(rows[2][1], Value::Int(5)));
        assert!(matches!(rows[3][1], Value::Float(n) if n.to_bits() == (-0.0f64).to_bits()));
        assert!(matches!(rows[4][1], Value::Float(-125.0)));
        assert!(matches!(rows[5][1], Value::Int(-9_007_199_254_740_993)));
        let other = &store.db.table("b").unwrap().rows;
        assert!(matches!(other[1][1], Value::Float(3.5)));
    }
}

#[test]
fn signed_inserts_rollback_across_workers_and_keep_arithmetic_unbound() {
    let statements = [
        "insert into a values(-7,+2)",
        "insert into b values(-3,-5),(-3,+6)",
    ]
    .map(parse);
    for workers in [1, 2] {
        let mut store = database();
        let error = Batch::prepare_executable(&mut store, &statements, workers)
            .unwrap()
            .execute()
            .unwrap_err();
        assert!(error.starts_with("ORA-00001"), "{error}");
        for name in ["a", "b"] {
            assert_eq!(store.db.table(name).unwrap().rows.len(), 1);
        }
        let compound = "insert into a values(7,-(3+2))";
        assert!(Batch::prepare_executable(&mut store, &[parse(compound)], workers).is_err());
        assert_eq!(run_sql_with(compound, &mut store), "1 row inserted");
        assert!(run_sql_with("select v from a where id=7", &mut store).contains("-5."));
    }
}

#[test]
fn pooled_replies_follow_sql_order_across_worker_changes() {
    let sql = [
        "select v from b where id>=1",
        "update a set v=7",
        "select v from c where id=2",
        "select v from a where id=1",
        "insert into d values(2,3)",
        "select count(*) from d where id>0",
        "select v from b where id=1",
    ];
    let statements = sql.map(parse);
    let mut reference = database();
    let expected = sql.map(|s| run_sql_with(s, &mut reference));
    let mut buffers = ReplyBuffers::default();
    for n in [4, 1, 2, 4] {
        let mut store = database();
        let plan = Batch::prepare_executable(&mut store, &statements, n).unwrap();
        assert_eq!(plan.execute_into(&mut buffers).unwrap(), expected);
    }
}

#[test]
fn pooled_shorter_text_after_growth_and_error_has_no_stale_bytes() {
    let mut store = database();
    let mut buffers = ReplyBuffers::default();
    run_sql_with(
        "create table t(id int primary key,v varchar2(9999))",
        &mut store,
    );
    let text = "서울".repeat(700);
    let insert = format!("insert into t values(1,'{text}'),(2,null),(3,'')");
    assert_eq!(run_sql_with(&insert, &mut store), "3 rows inserted");
    let all = [parse("select v from t where id>0")];
    let result = Batch::prepare_executable(&mut store, &all, 1)
        .unwrap()
        .execute_into(&mut buffers)
        .unwrap();
    assert_eq!(result, [format!("3 rows selected.\nV\n{text}\nNULL\n\n")]);
    let start = result[0].as_ptr();
    let failed = [
        "update a set v=0",
        "update t set v='broken'",
        "insert into t values(1,null)",
    ]
    .map(parse);
    let error = Batch::prepare(&mut store, &failed, 2)
        .unwrap()
        .execute_into(&mut buffers)
        .unwrap_err();
    assert!(error.starts_with("ORA-00001"));
    assert_eq!(
        run_sql_with("select v from t", &mut store),
        format!("3 rows selected.\nV\n{text}\nNULL\n\n")
    );
    let shorter = [parse("select v from a where id=1")];
    let out = Batch::prepare_executable(&mut store, &shorter, 1)
        .unwrap()
        .execute_into(&mut buffers)
        .unwrap();
    assert_eq!(out, ["1 rows selected.\nV\n20.000000000000000\n"]);
    assert_eq!(start, out[0].as_ptr());
}

#[test]
fn pooled_generic_and_native_replies_match_owned_bytes() {
    let statements = [
        "insert into a values(7,-(3+2))",
        "select count(*) from a",
        "select v from b",
    ]
    .map(parse);
    let mut store = database();
    let expected = Batch::prepare(&mut store, &statements, 2)
        .unwrap()
        .execute()
        .unwrap();
    assert_eq!(expected[0], "1 row inserted");
    let mut buffers = ReplyBuffers::default();
    let mut store = database();
    let result = Batch::prepare(&mut store, &statements, 2)
        .unwrap()
        .execute_into(&mut buffers)
        .unwrap();
    assert_eq!(result, expected);
}

#[test]
fn bound_constraints_follow_staged_values_and_rollback_across_tables() {
    let mut store = database();
    for sql in [
        "create table pairkey(x int,y int,v int not null,primary key(x,y))",
        "insert into pairkey values(1,2,3),(2,3,4)",
    ] {
        assert!(!run_sql_with(sql, &mut store).starts_with("ORA-"));
    }
    let show = "select x,y,v from pairkey order by x";
    let original = run_sql_with(show, &mut store);
    for workers in [1, 2] {
        for (update, error) in [
            (
                "update pairkey set y=null,v=null where x=1",
                "ORA-01400: cannot insert NULL into (Y)",
            ),
            (
                "update pairkey set v=8,v=null where x=1",
                "ORA-01400: cannot insert NULL into (V)",
            ),
            (
                "update pairkey set x=3,y=4 where x=1",
                "ORA-00001: unique constraint violated",
            ),
            (
                "update pairkey set x=8,y=9",
                "ORA-00001: unique constraint violated",
            ),
        ] {
            let sql = [
                "update a set v=v+7 where id=1",
                "insert into pairkey values(3,4,5)",
                "update pairkey set v=null,v=1 where x=2",
                update,
            ]
            .map(parse);
            let result = Batch::prepare_executable(&mut store, &sql, workers)
                .unwrap()
                .execute();
            assert_eq!(result.unwrap_err(), error);
            assert_eq!(run_sql_with(show, &mut store), original);
            assert_eq!(
                run_sql_with("select v from a where id=1", &mut store),
                "1 rows selected.\nV\n20.000000000000000\n"
            );
        }
    }
}

#[test]
fn failed_update_undo_skips_unpublished_cells_in_reordered_groups() {
    for workers in [1, 2, 3] {
        let mut store = Store::memory();
        let names = ["a", "b", "c"];
        for name in names {
            let ddl =
                format!("create table {name}(id int primary key, qty int not null, prev int)");
            assert!(run_sql_with(&ddl, &mut store).contains("created"));
            let insert = format!("insert into {name} values(1,5,0),(2,9,null)");
            assert_eq!(run_sql_with(&insert, &mut store), "2 rows inserted");
        }
        let read = |store: &mut Store| {
            names.map(|name| run_sql_with(&format!("select * from {name} order by id"), store))
        };
        let before = read(&mut store);
        let mut statements = vec![parse("update b set qty=qty+1,prev=qty where id=1"); 64];
        statements.extend(
            [
                "insert into a values(3,10,0)",
                "update a set id=4 where id=3",
                "update c set qty=0",
                "update b set id=3 where id=1",
                "update b set qty=qty+1 where id=3",
                "update b set qty=prev",
            ]
            .map(parse),
        );
        let error = Batch::prepare_executable(&mut store, &statements, workers)
            .unwrap()
            .execute()
            .unwrap_err();
        assert!(error.starts_with("ORA-01400"), "{error}");
        assert_eq!(read(&mut store), before, "workers={workers}");
    }
}

#[test]
fn unknown_destination_stops_batch_binding_before_execution() {
    let mut store = database();
    for invalid in [
        "update b set v=9,ghost=7 where id=1",
        "insert into b(id,ghost) values(2,7)",
        "insert into b(id,ghost) values(2,6+1)",
    ] {
        let sql = [parse("update a set v=v+1 where id=1"), parse(invalid)];
        for workers in [1, 2] {
            for strict in [false, true] {
                let error = if strict {
                    Batch::prepare_executable(&mut store, &sql, workers)
                } else {
                    Batch::prepare(&mut store, &sql, workers)
                }
                .err();
                assert_eq!(
                    error.as_deref(),
                    Some("ORA-00904: invalid identifier: GHOST"),
                    "{invalid}"
                );
            }
        }
    }
    for name in ["a", "b"] {
        let result = run_sql_with(&format!("select v from {name}"), &mut store);
        assert_eq!(result.trim(), "1 rows selected.\nV\n20.000000000000000");
    }
}

#[test]
fn prepared_set_ranges_follow_each_workers_table_order() {
    let setup = || {
        let mut store = Store::memory();
        for table in ["a", "b", "c"] {
            for sql in [
                format!("create table {table}(id int primary key, qty int not null, prev int, label varchar2(80))"),
                format!("insert into {table} values(1,5,null,'old'),(2,9,0,'next')"),
            ] {
                assert!(!run_sql_with(&sql, &mut store).contains("ORA-"));
            }
        }
        store
    };
    let requests = [
        "update c set qty=qty+1,prev=qty,label='new' where id=1",
        "update a set qty=qty+3 where id=2",
        "update c set qty=qty+prev,prev=qty where id=1",
        "update b set label='held',qty=qty+1+2+3+4+5 where id=1",
        "update a set qty=qty+99,prev=qty where id=8",
        "update c set label='done' where id=1",
        "update b set prev=qty where id=2",
    ];
    let statements = requests.map(parse);
    let mut control = setup();
    let expected = requests.map(|sql| run_sql_with(sql, &mut control));
    assert_eq!(expected[4], "0 rows updated");
    for workers in [1, 2, 3] {
        for strict in [true, false] {
            let mut store = setup();
            let plan = if strict {
                Batch::prepare_executable(&mut store, &statements, workers)
            } else {
                Batch::prepare(&mut store, &statements, workers)
            };
            assert_eq!(plan.unwrap().execute().unwrap(), expected);
            for table in ["a", "b", "c"] {
                let read = format!("select * from {table} order by id");
                assert_eq!(
                    run_sql_with(&read, &mut store),
                    run_sql_with(&read, &mut control)
                );
            }
        }
    }
}

#[test]
fn prepared_indexes_follow_writes_across_groups_and_snapshot_rollback() {
    use oracle_rust::sql::ast::Value;
    let mut initial = Store::memory();
    for (name, base) in [("a", 0), ("b", 500)] {
        let ddl = format!("create table {name}(id int primary key, grp int, v int)");
        assert!(run_sql_with(&ddl, &mut initial).contains("created"));
        initial.db.table_mut(name).unwrap().rows = (0..128)
            .map(|i| vec![Value::Int(i + base), Value::Int(1), Value::Int(i)])
            .collect();
    }
    let first = "select v from a where grp=1 order by v fetch first 1 rows only";
    let requests = [
        first,
        "select v from b where id=7",
        "update a set v=-3 where id=127",
        "update b set v=42 where id=507",
        first,
        "update a set id=300 where id=7",
        "select v from a where id=7",
        "select v from a where id=300",
        "insert into a values(7,1,-9)",
        "select v from b where id=507",
        "select v from a where id=7",
        first,
    ];
    let mut control = Store::memory();
    control.db = initial.db.clone();
    let expected = requests.map(|sql| run_sql_with(sql, &mut control));
    assert!(expected.iter().all(|reply| !reply.starts_with("ORA-")));
    assert!(expected[4].contains("-3."));
    assert!(expected[11].contains("-9."));
    let statements = requests.map(parse);
    let mut failing = statements.to_vec();
    failing.push(parse("insert into a values(300,1,0)"));
    for workers in [1, 2] {
        let mut store = Store::memory();
        store.db = initial.db.clone();
        store.begin();
        store.savepoint("before");
        for abort in [true, false] {
            let batch = if abort { &failing[..] } else { &statements };
            let result = Batch::prepare_executable(&mut store, batch, workers)
                .unwrap()
                .execute();
            if abort {
                assert!(result.unwrap_err().contains("ORA-00001"));
            } else {
                assert_eq!(result.unwrap(), expected);
                assert!(store.rollback_to_savepoint("before"));
            }
            for name in ["a", "b"] {
                let query = format!("select * from {name} order by id");
                assert_eq!(
                    run_sql_with(&query, &mut store),
                    run_sql_with(&query, &mut initial)
                );
            }
        }
    }
}

#[test]
fn singleton_updates_reuse_storage_and_recheck_keys_after_growth() {
    use oracle_rust::sql::ast::Value;
    let mut store = database();
    let ddl = "create table w(id int primary key, city varchar2(20), total int not null)";
    assert!(run_sql_with(ddl, &mut store).contains("created"));
    assert_eq!(
        run_sql_with("insert into w values(1,'Seoul',100)", &mut store),
        "1 row inserted"
    );
    let storage = |store: &Store| {
        let row = &store.db.table("w").unwrap().rows[0];
        let Value::Text(city) = &row[1] else {
            panic!("missing city")
        };
        (row.as_ptr(), city.as_ptr())
    };
    let initial = storage(&store);
    let update = [
        "update w set total=total+25 where id=1",
        "update w set id=9,total=total+5 where id=1",
        "select city,total from w where id=9",
    ]
    .map(parse);
    let replies = Batch::prepare_executable(&mut store, &update, 1)
        .unwrap()
        .execute()
        .unwrap();
    assert_eq!(
        replies[2],
        "1 rows selected.\nCITY | TOTAL\nSeoul | 130.000000000000000\n"
    );
    assert_eq!(storage(&store), initial, "copied the row or its city");

    let before = run_sql_with("select * from w", &mut store);
    for workers in [1, 2] {
        let collision = [
            "update a set v=v+1",
            "update w set id=7,total=total-10",
            "insert into w values(2,'Busan',35)",
            "update w set id=2 where id=7",
        ]
        .map(parse);
        let err = Batch::prepare_executable(&mut store, &collision, workers)
            .unwrap()
            .execute()
            .unwrap_err();
        assert_eq!(err, "ORA-00001: unique constraint violated");
        assert_eq!(run_sql_with("select * from w", &mut store), before);
        assert_eq!(
            run_sql_with("select v from a", &mut store),
            "1 rows selected.\nV\n20.000000000000000\n"
        );
    }
}
