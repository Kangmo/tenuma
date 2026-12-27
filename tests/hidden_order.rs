use oracle_rust::{
    mlir::select_rows,
    sql::{batch::parse_batch, run_sql_with},
    store::Store,
};

fn fixture() -> Store {
    let mut store = Store::memory();
    for sql in [
        r#"create table jobs(id int,label varchar2(16),priority int,"a.b" int)"#,
        "insert into jobs values(1,'one',3,7),(2,'two',1,9),(3,'three',null,8),(4,'four',1,6)",
        "create table scores(id int,priority int)",
        "insert into scores values(1,2),(2,3),(3,1),(4,4)",
    ] {
        let result = run_sql_with(sql, &mut store);
        assert!(!result.starts_with("ORA-"), "{result}");
    }
    store
}

fn check(store: &mut Store, sql: &str, name: &str, expected: &[&str]) {
    let statements = parse_batch(&[sql], 1).unwrap();
    let (names, rows) = select_rows(store, &statements[0]).unwrap_or_else(|e| panic!("{sql}: {e}"));
    assert_eq!(names, [name], "{sql}");
    assert!(rows.iter().all(|row| row.len() == 1), "{sql}: {rows:?}");
    let values: Vec<_> = rows.iter().map(|row| row[0].to_text()).collect();
    assert_eq!(values, expected, "{sql}");
}

#[test]
fn hidden_order_respects_owner_alias_ordinal_nulls_and_ties() {
    let mut store = fixture();
    for filter in ["", " where id>0"] {
        let query =
            |order: &str| format!("select label as priority from jobs j{filter} order by {order}");
        for order in ["1", "priority"] {
            check(
                &mut store,
                &query(order),
                "PRIORITY",
                &["four", "one", "three", "two"],
            );
        }
        check(
            &mut store,
            &query("j.priority, id desc"),
            "PRIORITY",
            &["four", "two", "one", "three"],
        );
        check(
            &mut store,
            &query("j.priority desc nulls last"),
            "PRIORITY",
            &["one", "two", "four", "three"],
        );
        check(
            &mut store,
            &query(r#"j."a.b""#),
            "PRIORITY",
            &["four", "one", "three", "two"],
        );
        check(
            &mut store,
            &query("j.priority fetch first 1 rows with ties"),
            "PRIORITY",
            &["two", "four"],
        );
        check(
            &mut store,
            &query("j.priority nulls first offset 1 rows fetch next 2 rows only"),
            "PRIORITY",
            &["two", "four"],
        );
    }
}

#[test]
fn hidden_order_survives_join_pruning_grouping_and_windows() {
    let mut store = fixture();
    check(
        &mut store,
        "select j.label from jobs j join scores s on j.id=s.id order by s.priority",
        "LABEL",
        &["three", "one", "two", "four"],
    );
    check(
        &mut store,
        "select count(*) n from jobs group by priority order by priority",
        "N",
        &["2", "1", "1"],
    );
    check(
        &mut store,
        "select upper(label) name from jobs order by priority,id",
        "NAME",
        &["TWO", "FOUR", "ONE", "THREE"],
    );
    check(
        &mut store,
        "select row_number() over(order by id) n from jobs order by priority,id",
        "N",
        &["2", "4", "1", "3"],
    );
    check(
        &mut store,
        "select distinct label as name from jobs order by jobs.label",
        "NAME",
        &["four", "one", "three", "two"],
    );
}

#[test]
fn hidden_order_rejects_illegal_sort_keys_even_on_empty_input() {
    let mut store = fixture();
    for (sql, code) in [
        (
            "select label as priority from jobs where id<0 order by fake.priority",
            "ORA-00904",
        ),
        ("select label from jobs order by priority,2", "ORA-00904"),
        ("select label from jobs order by missing", "ORA-00904"),
        (
            "select distinct label from jobs order by priority",
            "ORA-01791",
        ),
        (
            "select count(*) from jobs group by priority order by id",
            "ORA-00979",
        ),
        (
            "select j.label from jobs j join scores s on s.id=j.id order by priority",
            "ORA-00918",
        ),
    ] {
        let reply = run_sql_with(sql, &mut store);
        assert!(reply.starts_with(code), "{sql}: {reply}");
    }
}

#[test]
fn hidden_order_stays_inside_its_query_block() {
    let mut store = fixture();
    let union =
        "select label as name from jobs where id<3 union all select label from jobs where id>=3";
    assert!(
        run_sql_with(&format!("{union} order by priority"), &mut store).starts_with("ORA-00904")
    );
    check(
        &mut store,
        &format!("{union} order by name fetch first 2 rows only"),
        "NAME",
        &["four", "one"],
    );
    check(
        &mut store,
        &format!("{union} order by 1 desc offset 1 rows fetch next 1 rows only"),
        "NAME",
        &["three"],
    );
    check(&mut store,"select label from jobs where id=1 union all (select label from jobs order by priority,id desc fetch first 1 rows only)", "LABEL", &["one","four"]);
    check(&mut store,"select label from jobs union all select label from jobs order by 1 fetch first 1 rows with ties", "LABEL", &["four","four"]);
}

#[test]
fn hidden_order_does_not_turn_literal_text_into_a_column() {
    check(
        &mut fixture(),
        "select label from jobs order by 'priority',id",
        "LABEL",
        &["one", "two", "three", "four"],
    );
}

#[test]
fn hidden_order_constant_keys_tie_and_numeric_quotes_stay_names() {
    let mut store = fixture();
    check(
        &mut store,
        "select label from jobs order by 'priority' fetch first 1 rows with ties",
        "LABEL",
        &["one", "two", "three", "four"],
    );
    check(
        &mut store,
        "select label from jobs fetch first 1 rows with ties",
        "LABEL",
        &["one"],
    );
    check(
        &mut store,
        r#"select label as "2" from jobs order by "2""#,
        "2",
        &["four", "one", "three", "two"],
    );
    check(
        &mut store,
        "select upper(label) from jobs order by upper(label)",
        r#"UPPER("LABEL")"#,
        &["FOUR", "ONE", "THREE", "TWO"],
    );
}

#[test]
fn hidden_order_legacy_row_helper_preserves_multikey_priority() {
    use oracle_rust::sql::{ast::Value::Int, sort_and_limit_rows};
    let mut rows = vec![
        vec![Int(2), Int(8)],
        vec![Int(1), Int(3)],
        vec![Int(1), Int(6)],
    ];
    sort_and_limit_rows(
        &["A".into(), "B".into()],
        &mut rows,
        &[
            ("missing".into(), true, false),
            ("A".into(), true, false),
            ("2".into(), false, false),
        ],
        Some(2),
    );
    assert_eq!(rows.len(), 2);
    assert!(matches!(rows[0].as_slice(), [Int(1), Int(6)]));
    assert!(matches!(rows[1].as_slice(), [Int(1), Int(3)]));
}

#[test]
fn hidden_order_null_does_not_tie_with_the_text_null() {
    let mut store = Store::memory();
    run_sql_with(
        "create table msg(id varchar2(10), k varchar2(10))",
        &mut store,
    );
    run_sql_with(
        "insert into msg values ('a',null),('b','NULL'),('c','zz'),('d',null)",
        &mut store,
    );
    check(
        &mut store,
        "select id from msg order by k nulls first fetch first 1 rows with ties",
        "ID",
        &["a", "d"],
    );
    check(
        &mut store,
        "select id from msg order by k desc nulls last offset 1 rows fetch next 1 rows with ties",
        "ID",
        &["b"],
    );
}

#[test]
fn hidden_order_keeps_parenthesized_compound_limits_and_procedural_substitution() {
    let mut store = fixture();
    let sql = "(select label from jobs union all select label from jobs order by 1 fetch first 3 rows only) order by 1 desc offset 1 rows fetch next 1 rows only";
    check(&mut store, sql, "LABEL", &["four"]);
    let block = "declare x varchar2(20); begin select (select label from jobs where id=1 union all select label from jobs where id>1 order by label desc offset 1 rows fetch next 1 rows only) into x from dual; dbms_output.put_line(x); end;";
    assert_eq!(run_sql_with(block, &mut store).trim(), "three");
}
