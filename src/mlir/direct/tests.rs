use crate::sql::{
    batch::{parse_batch, Batch},
    run_sql_with,
};
use crate::store::Store;

thread_local! {
    pub(super) static VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn jobs() -> Store {
    let mut store = Store::memory();
    let ddl = "create table jobs(zone number, id number, priority number, done number)";
    assert_eq!(run_sql_with(ddl, &mut store), "Table JOBS created");
    let mut rows = Vec::new();
    for id in 0..64 {
        let done = if id < 4 { "1" } else { "null" };
        for (zone, priority) in [(1, id / 2), (2, 40 - id / 2)] {
            rows.push(format!("({zone},{id},{priority},{done})"));
        }
    }
    let insert = format!("insert into jobs values {}", rows.join(","));
    assert_eq!(run_sql_with(&insert, &mut store), "128 rows inserted");
    store
}

fn prepared(store: &mut Store, sql: &[&str]) -> (Vec<String>, usize) {
    let statements = parse_batch(sql, 1).unwrap();
    let plan = Batch::prepare_executable(store, &statements, 1).unwrap();
    assert_eq!(plan.prebound_statements(), sql.len());
    VISITS.set(0);
    let replies = plan.execute().unwrap();
    (replies, VISITS.replace(0))
}

const FIRST: &str = "select id,priority from jobs where zone=1 and done is null
                     order by priority asc fetch first 1 rows only";

fn reply(id: i32, priority: i32) -> String {
    format!("1 rows selected.\nID | PRIORITY\n{id}.000000000000000 | {priority}.000000000000000\n")
}

#[test]
fn ordered_groups_stop_at_the_first_match_and_keep_ties_stable() {
    let mut store = jobs();
    let descending = "select id,priority from jobs where zone=2 and done is null
                      order by 2 desc fetch first 1 rows only";
    let (results, visits) = prepared(&mut store, &[FIRST, descending]);
    assert_eq!(results, [reply(4, 2), reply(4, 38)]);
    assert_eq!(visits, 10);
}

#[test]
fn each_prepared_read_checks_the_current_order() {
    let mut store = jobs();
    let changes = [
        "update jobs set done=1 where zone=1 and id=4",
        FIRST,
        "update jobs set priority=1 where zone=1 and id=60",
        FIRST,
        "insert into jobs values(1,64,0,null)",
        FIRST,
    ];
    let (results, visits) = prepared(&mut store, &changes);
    assert_eq!(results[0], "1 row updated");
    assert_eq!(results[1], reply(5, 2));
    assert_eq!(results[2], "1 row updated");
    assert_eq!(results[3], reply(60, 1));
    assert_eq!(results[4], "1 row inserted");
    assert_eq!(results[5], reply(64, 0));
    assert_eq!(visits, 6 + 64 + 65);
}

#[test]
fn nulls_multiple_keys_and_empty_matches_keep_full_selection() {
    let mut store = jobs();
    let queries = [
        "select id,priority from jobs where zone=1 and done is null
         order by priority,id desc fetch first 1 rows only",
        "select id,priority from jobs where zone=1 and id<0
         order by priority fetch first 1 rows only",
        "update jobs set priority=null where zone=1 and id=50",
        "select id,priority from jobs where zone=1 and done is null
         order by priority nulls first fetch first 1 rows only",
    ];
    let (results, visits) = prepared(&mut store, &queries);
    assert_eq!(results[0], reply(5, 2));
    assert_eq!(results[1], "0 rows selected.\n");
    assert_eq!(results[2], "1 row updated");
    assert_eq!(
        results[3],
        "1 rows selected.\nID | PRIORITY\n50.000000000000000 | NULL\n"
    );
    assert_eq!(visits, 3 * 64);
}
