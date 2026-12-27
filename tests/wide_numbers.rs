//! Integers in a shared binary64 candidate bucket must remain distinct.
use oracle_rust::{
    sql::{
        ast::Value,
        batch::{parse_batch, Batch},
        cmp_val, run_sql_with,
    },
    store::Store,
};
use std::cmp::Ordering::{Equal, Greater, Less};

const BOUNDARY: i64 = 1_i64 << f64::MANTISSA_DIGITS;

fn fixture() -> Store {
    let mut store = Store::memory();
    for sql in [
        "create table a(id int primary key,n number)",
        "insert into a values(1,9007199254740992),(2,9007199254740993),(3,9),
            (4,-9007199254740993),(5,-9007199254740992)",
        "create table b(id int primary key,n number)",
        "insert into b values(6,9007199254740992),(7,-9007199254740993)",
    ] {
        assert!(!run_sql_with(sql, &mut store).contains("ORA-"));
    }
    store
}

fn execute(store: &mut Store, sql: &[&str], workers: usize) -> Vec<String> {
    let parsed = parse_batch(sql, workers).unwrap();
    let plan = Batch::prepare_executable(store, &parsed, workers).unwrap();
    assert_eq!(plan.prebound_statements(), sql.len());
    plan.execute().unwrap()
}

#[test]
fn mixed_comparisons_resolve_rounded_ties_in_both_directions() {
    for (integer, float, order) in [
        (BOUNDARY + 1, BOUNDARY as f64, Greater),
        (-BOUNDARY - 1, -(BOUNDARY as f64), Less),
        (BOUNDARY + 3, (BOUNDARY + 4) as f64, Less),
        (BOUNDARY, BOUNDARY as f64, Equal),
        (i64::MAX, i64::MAX as f64, Less),
        (i64::MIN, i64::MIN as f64, Equal),
        (i64::MIN + 1, i64::MIN as f64, Greater),
        (0, -0.0, Equal),
        (1, 1.25, Less),
        (-1, -1.25, Greater),
        (i64::MAX, f64::INFINITY, Less),
    ] {
        let (a, b) = (Value::Int(integer), Value::Float(float));
        assert_eq!(cmp_val(&a, &b), order, "{integer} vs {float}");
        assert_eq!(cmp_val(&b, &a), order.reverse());
    }
}

#[test]
fn template_binding_order_preserves_each_integer_and_each_row() {
    let cases = [
        ("select id from a where n=9", 3),
        ("select id from a where n=9007199254740993", 2),
        ("select id from a where n=9007199254740992", 1),
        ("select id from a where n=-9007199254740993", 4),
        ("select id from a where n=-9007199254740992", 5),
        ("select id from a where n=9007199254740992.0", 1),
    ];
    let mut store = fixture();
    for start in 0..cases.len() {
        let mut rotated = cases;
        rotated.rotate_left(start);
        let sql = rotated.map(|(statement, _)| statement);
        let results = execute(&mut store, &sql, 1);
        for ((statement, id), actual) in rotated.into_iter().zip(results) {
            let expected = format!("1 rows selected.\nID\n{id}.000000000000000\n");
            assert_eq!(actual, expected, "{statement}");
            assert_eq!(run_sql_with(statement, &mut store), expected);
        }
    }
}

#[test]
fn wide_updates_change_one_row_per_worker_and_rollback() {
    let sql = [
        "update a set n=11 where n=9007199254740993",
        "update b set n=9007199254740993 where id=6",
        "select id from a where n=11",
        "select n from b where id=6",
    ];
    for workers in [1, 2] {
        let mut store = fixture();
        store.begin();
        let output = execute(&mut store, &sql, workers);
        assert_eq!(output[0], "1 row updated");
        assert_eq!(output[1], "1 row updated");
        assert_eq!(output[2], "1 rows selected.\nID\n2.000000000000000\n");
        assert_eq!(output[3], "1 rows selected.\nN\n9007199254740993\n");
        let cell = |db: &Store, table: &str, i: usize| match db.db.table(table).unwrap().rows[i][1]
        {
            Value::Int(n) => n,
            ref value => panic!("unexpected value {value:?}"),
        };
        assert_eq!(cell(&store, "a", 0), BOUNDARY);
        assert_eq!(cell(&store, "b", 0), BOUNDARY + 1);
        store.rollback().unwrap();
        assert_eq!(cell(&store, "a", 1), BOUNDARY + 1);
        assert_eq!(cell(&store, "b", 0), BOUNDARY);
    }
}

#[test]
fn packed_groups_recheck_keys_measures_and_thresholds() {
    let mut store = Store::memory();
    run_sql_with("create table t(id number,g number,n number)", &mut store);
    let rows = (0..64)
        .map(|id| format!("({id},1,{})", BOUNDARY + 1 - id % 2))
        .collect::<Vec<_>>();
    let insert = format!("insert into t values {}", rows.join(","));
    assert_eq!(run_sql_with(&insert, &mut store), "64 rows inserted");
    let queries = [
        "select count(*) from t where n=9007199254740992 and id<64",
        "select count(*) from t where n=9007199254740992.0 and id<64",
        "select count(*) from t where g=1 and n>9007199254740992.0",
        "select count(*) from t where g=1 and n<9007199254740993",
        "select count(*) from t where n=9007199254740993",
        "select count(*) from t where n=9007199254740992",
    ];
    for (sql, reply) in queries.iter().zip(execute(&mut store, &queries, 1)) {
        assert_eq!(reply, "1 rows selected.\nCOUNT(*)\n32\n", "{sql}");
        assert_eq!(run_sql_with(sql, &mut store), reply);
    }
    let first = "select id,n from t where g=1 order by n fetch first 1 rows only";
    let expected = "1 rows selected.\nID | N\n1.000000000000000 | 9007199254740992\n";
    assert_eq!(execute(&mut store, &[first], 1), [expected]);
    assert_eq!(run_sql_with(first, &mut store), expected);
}

#[test]
fn ordinary_projections_returning_and_order_keep_exact_values() {
    let mut store = fixture();
    let returning = "insert into b values(8,9223372036854775807) returning n";
    assert_eq!(
        run_sql_with(returning, &mut store).trim(),
        "1 row inserted\n9223372036854775807"
    );
    let output = run_sql_with("select n from a order by n", &mut store);
    assert_eq!(
        output.lines().skip(2).collect::<Vec<_>>(),
        [
            "-9007199254740993",
            "-9007199254740992",
            "9.000000000000000",
            "9007199254740992",
            "9007199254740993",
        ]
    );
    let count = "select count(*) from b where n<9223372036854775808.0";
    assert_eq!(
        run_sql_with(count, &mut store),
        "1 rows selected.\nCOUNT(*)\n3\n"
    );
}

#[test]
fn indexed_join_and_numeric_set_check_collisions() {
    let mut store = fixture();
    let join = "select count(*) from a join b on a.n=b.n";
    assert_eq!(
        run_sql_with(join, &mut store),
        "1 rows selected.\nCOUNT(*)\n2\n"
    );
    let member = "select count(*) from a where n in
        (0,1,2,3,4,5,6,7,8,10,11,12,13,14,15,9007199254740992.0)";
    assert_eq!(
        run_sql_with(member, &mut store),
        "1 rows selected.\nCOUNT(*)\n1\n"
    );
}

#[test]
fn plsql_uses_typed_code_for_wide_literals() {
    let block = "declare n number := 9007199254740993;
        begin if n=9007199254740992 then dbms_output.put_line(0);
        else dbms_output.put_line(n); end if; end;";
    assert_eq!(
        run_sql_with(block, &mut fixture()).trim(),
        "9007199254740993"
    );
}

#[test]
fn typed_integer_edges_do_not_wrap_or_abort_the_batch() {
    let mut store = fixture();
    run_sql_with(
        "insert into a values(8,9223372036854775807),(9,-9223372036854775807)",
        &mut store,
    );
    let sql = [
        "update a set n=n-1 where id=9",
        "update a set n=n+1 where id=8",
        "select n from a where id=8",
        "select n from a where id=9",
    ];
    let replies = execute(&mut store, &sql, 1);
    assert_eq!(
        replies[2],
        "1 rows selected.\nN\n9223372036854775808.000000000000000\n"
    );
    assert_eq!(replies[3], "1 rows selected.\nN\n-9223372036854775808\n");
    for (expr, expected) in [
        ("-n", "9223372036854775808.000000000000000"),
        ("abs(n)", "9223372036854775808.000000000000000"),
        ("n/(-1)", "9223372036854775808.000000000000000"),
        ("mod(n,-1)", "0"),
        ("(n)%(-1)", "0"),
        ("n*2", "-18446744073709551616.000000000000000"),
        ("n-1", "-9223372036854775808.000000000000000"),
        ("n-0.5", "-9223372036854775808.000000000000000"),
        ("0.5-n", "9223372036854775808.000000000000000"),
    ] {
        let query = format!("select {expr} from a where id=9");
        let result = run_sql_with(&query, &mut store);
        assert_eq!(result.lines().nth(2), Some(expected), "{query} => {result}");
    }
}
