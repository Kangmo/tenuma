use crate::sql::{
    batch::{parse_batch, Batch},
    run_sql_with,
};
use crate::store::Store;

thread_local! {
    pub(super) static LAST_SLOTS: std::cell::Cell<*const usize> = const { std::cell::Cell::new(std::ptr::null()) };
    pub(super) static ORDER_VISITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(super) static STREAM_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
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

#[test]
fn unordered_projection_streams_full_and_indexed_hits_without_positions() {
    let mut store = jobs();
    for (condition, hits, visits) in [
        ("id>=0", 128, 128),
        ("zone=1 and id<3", 3, 64),
        ("zone=2 and id>=63", 1, 64),
        ("zone=2 and id<0", 0, 64),
    ] {
        let query = format!("select id,priority from jobs where {condition}");
        let parsed = parse_batch(&[&query], 1).unwrap();
        let mut plan = super::Plan::bind(&parsed[0], &store).unwrap();
        let mut rows = Vec::new();
        let mut selected = Vec::new();
        VISITS.set(0);
        plan.run(&mut store, &mut selected, super::Output::Rows(&mut rows))
            .unwrap();
        assert_eq!(rows.len(), hits);
        assert_eq!(VISITS.get(), visits, "{condition}");
        assert_eq!(
            selected.capacity(),
            0,
            "{condition} buffered {} positions",
            selected.len()
        );
        let mut plan = super::Plan::bind(&parsed[0], &store).unwrap();
        let mut text = super::ReplyText::default();
        plan.reply_into(&mut store, &mut selected, &mut text)
            .unwrap();
        assert_eq!(
            selected.capacity(),
            0,
            "{condition} buffered {} positions",
            selected.len()
        );
    }
}

#[test]
fn streamed_counts_charge_only_visible_digits_and_roll_back_on_overflow() {
    let mut store = jobs();
    let mut queries = vec!["update jobs set priority=7 where zone=1 and id=0".to_owned()];
    let mut expected = vec!["1 row updated".to_owned()];
    for count in [0, 1, 9, 10, 63, 64, 99, 100, 127, 128] {
        queries.push(format!("select id from jobs where rownum<={count}"));
        let mut reply = format!("{count} rows selected.\n");
        if count > 0 {
            reply.push_str("ID\n");
        }
        for n in 0..count {
            reply.push_str(&format!("{}.000000000000000\n", n / 2));
        }
        expected.push(reply);
    }
    let sql: Vec<_> = queries.iter().map(String::as_str).collect();
    let parsed = parse_batch(&sql, 1).unwrap();
    let bytes = expected.join("\n").len();
    let mut pool = crate::sql::batch::ReplyBuffers::default();
    for limit in [bytes - 1, bytes, bytes + 1] {
        store.reply_limit = Some(limit);
        let result = Batch::prepare_executable(&mut store, &parsed, 1)
            .unwrap()
            .execute_into(&mut pool);
        if limit < bytes {
            assert_eq!(result.unwrap_err(), crate::mlir::REPLY_TOO_LARGE);
            assert!(matches!(
                store.db.table("jobs").unwrap().rows[0][2],
                crate::sql::ast::Value::Int(0)
            ));
        } else {
            assert_eq!(result.unwrap(), expected);
        }
    }
}

#[test]
fn every_direct_width_streams_repeated_text_null_and_wide_cells() {
    let mut store = Store::memory();
    run_sql_with(
        "create table mixed(id int,v varchar2(30),n int)",
        &mut store,
    );
    assert_eq!(
        run_sql_with(
            "insert into mixed values(1,'서울',9007199254740993),(2,'',null)",
            &mut store
        ),
        "2 rows inserted"
    );
    for width in 1..=super::MAX_COLUMNS {
        let names: Vec<_> = ["V", "N"].into_iter().cycle().take(width).collect();
        let query = format!("select {} from mixed where id>0", names.join(","));
        let mut expected = format!("2 rows selected.\n{}\n", names.join(" | "));
        for fields in [["서울", "9007199254740993"], ["", "NULL"]] {
            let row: Vec<_> = fields.into_iter().cycle().take(width).collect();
            expected.push_str(&row.join(" | "));
            expected.push('\n');
        }
        assert_eq!(run_sql_with(&query, &mut store), expected, "width {width}");
        let (results, visits) = prepared(&mut store, &[&query]);
        assert_eq!(visits, 2);
        assert_eq!(results, [expected], "width {width}");
    }
}

#[test]
fn final_count_digits_obey_the_single_reply_limit_after_reuse() {
    let mut store = jobs();
    let mut pool = crate::sql::batch::ReplyBuffers::default();
    for n in [100, 1, 10, 0, 99, 128] {
        let query = format!("select id from jobs where rownum<={n}");
        store.reply_limit = None;
        let expected = run_sql_with(&query, &mut store);
        assert!(expected.starts_with(&format!("{n} rows selected.\n")));
        let parsed = parse_batch(&[&query], 1).unwrap();
        for limit in [expected.len() - 1, expected.len()] {
            store.reply_limit = Some(limit);
            let result = Batch::prepare_executable(&mut store, &parsed, 1)
                .unwrap()
                .execute_into(&mut pool);
            if limit == expected.len() {
                assert_eq!(result.unwrap(), [expected.as_str()]);
            } else {
                assert_eq!(result.unwrap_err(), crate::mlir::REPLY_TOO_LARGE);
            }
        }
    }
}

#[test]
fn last_candidate_finishes_the_projection_in_the_same_native_site() {
    let mut store = jobs();
    for (predicate, count, visits) in [
        ("zone=1 and id>=63", 1, 64),
        ("zone=2 and id<0", 0, 64),
        ("zone=77", 0, 0),
        ("id>=0", 128, 128),
    ] {
        let sql = format!("select id from jobs where {predicate}");
        STREAM_CALLS.set(0);
        let (replies, actual) = prepared(&mut store, &[&sql]);
        assert_eq!(actual, visits);
        assert!(replies[0].starts_with(&format!("{count} rows selected.\n")));
        assert_eq!(STREAM_CALLS.get(), visits.max(1), "{predicate}");
    }
    let mut points = Store::memory();
    run_sql_with(
        "create table keys(id number primary key,v int)",
        &mut points,
    );
    let values = (1..=128)
        .map(|i| format!("({i},1)"))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(
        run_sql_with(&format!("insert into keys values {values}"), &mut points),
        "128 rows inserted"
    );
    for (predicate, count) in [("id=4", 1), ("id=4 and v<0", 0)] {
        STREAM_CALLS.set(0);
        let query = format!("select v from keys where {predicate}");
        let (output, visits) = prepared(&mut points, &[&query]);
        assert_eq!(visits, 1);
        assert!(output[0].starts_with(&format!("{count} rows selected.\n")));
        assert_eq!(STREAM_CALLS.get(), 1, "{predicate}");
    }
}

#[test]
fn small_paired_probes_check_residuals_and_follow_live_rows() {
    let mut store = Store::memory();
    let ddl = "create table jobs(zone number, id number, priority number, done number)";
    assert_eq!(run_sql_with(ddl, &mut store), "Table JOBS created");
    let rows = (1..=8)
        .map(|id| format!("(1,{id},{id},null)"))
        .collect::<Vec<_>>()
        .join(",");
    let insert = format!("insert into jobs values {rows}");
    assert_eq!(run_sql_with(&insert, &mut store), "8 rows inserted");
    let hit = "select id,priority from jobs where id=4 and zone=1";
    let wrong_zone = "select id,priority from jobs where id=4 and zone=2";
    let missing = "select id,priority from jobs where id=99 and zone=1";
    let (answers, visits) = prepared(&mut store, &[hit, wrong_zone, missing]);
    assert_eq!(answers[0], reply(4, 4));
    assert_eq!(answers[1], "0 rows selected.\n");
    assert_eq!(answers[2], answers[1]);
    // All zones coincide. The primary bucket supplies one candidate for
    // either zone, and the native residual must reject the second.
    assert_eq!(visits, 2);

    store.begin();
    let (answers, visits) = prepared(
        &mut store,
        &[
            hit,
            "update jobs set priority=5 where id=4 and zone=1",
            "insert into jobs values (1,4,9,null)",
            hit,
        ],
    );
    assert_eq!(answers[0], reply(4, 4));
    assert_eq!(answers[1], "1 row updated");
    assert_eq!(answers[2], "1 row inserted");
    assert_eq!(
        answers[3],
        concat!(
            "2 rows selected.\nID | PRIORITY\n",
            "4.000000000000000 | 5.000000000000000\n",
            "4.000000000000000 | 9.000000000000000\n"
        )
    );
    assert_eq!(visits, 3);
    store.rollback().unwrap();
    assert_eq!(prepared(&mut store, &[hit]), (vec![reply(4, 4)], 1));
    let single = "select id,priority from jobs where id=4";
    assert_eq!(prepared(&mut store, &[single]), (vec![reply(4, 4)], 8));
}

#[test]
fn reuse_group_order_without_reusing_the_winning_row() {
    let mut store = jobs();
    let second = "select id,priority from jobs where zone=2 and done is null
                  order by priority desc fetch first 1 rows only";
    ORDER_VISITS.set(0);
    let (rows, visits) = prepared(
        &mut store,
        &[
            FIRST,
            second,
            "update jobs set done=1 where zone=1 and id=4",
            FIRST,
            second,
            "update jobs set done=null where zone=1 and id=0",
            FIRST,
        ],
    );
    assert_eq!(
        rows,
        [
            reply(4, 2),
            reply(4, 38),
            "1 row updated".into(),
            reply(5, 2),
            reply(4, 38),
            "1 row updated".into(),
            reply(0, 0)
        ]
    );
    assert_eq!(visits, 5 + 5 + 6 + 5 + 1);
    assert_eq!(ORDER_VISITS.get(), 2 * 64);
}

#[test]
fn group_order_is_scoped_to_key_direction_and_live_values() {
    let mut store = jobs();
    let reverse = "select id,priority from jobs where zone=1 and done is null
                   order by priority desc fetch first 1 rows only";
    let other = "select id,priority from jobs where zone=2 and done is null
                 order by priority asc fetch first 1 rows only";
    let by_id = "select id,priority from jobs where zone=1 and done is null
                 order by id asc fetch first 1 rows only";
    let (rows, _) = prepared(
        &mut store,
        &[
            FIRST,
            reverse,
            other,
            "update jobs set priority=-1 where zone=1 and id=60",
            by_id,
            FIRST,
            "update jobs set priority=30 where zone=1 and id=60",
            FIRST,
            "insert into jobs values(1,64,-2,null)",
            FIRST,
        ],
    );
    assert_eq!(rows[0], reply(4, 2));
    assert_eq!(rows[1], reply(62, 31));
    assert_eq!(rows[2], reply(62, 9));
    assert_eq!(rows[4], reply(4, 2));
    assert_eq!(rows[5], reply(60, -1));
    assert_eq!(rows[7], reply(4, 2));
    assert_eq!(rows[9], reply(64, -2));
}

#[test]
fn single_reply_stops_before_materializing_a_rejected_scan() {
    let mut store = jobs();
    store.reply_limit = Some(25);
    VISITS.set(0);
    assert_eq!(
        run_sql_with("select id from jobs where id>=0", &mut store),
        crate::mlir::REPLY_TOO_LARGE
    );
    assert_eq!(VISITS.get(), 1);
}

#[test]
fn single_reply_matches_owned_rows_across_count_boundaries() {
    let mut store = jobs();
    for query in [
        "select id,done from jobs where rownum<=1",
        "select id,done from jobs where rownum<=10",
        "select id,done from jobs where rownum<=100",
        "select id from jobs where id<0",
        "select count(*) from jobs where zone=1",
        FIRST,
        "select distinct id from jobs where id<2 order by id",
    ] {
        store.reply_limit = None;
        let parsed = parse_batch(&[query], 1).unwrap();
        let (cols, rows) = crate::mlir::select_rows(&mut store, &parsed[0]).unwrap();
        let expected = crate::mlir::format_result(&cols, &rows);
        assert_eq!(run_sql_with(query, &mut store), expected);
        store.reply_limit = Some(expected.len());
        assert_eq!(run_sql_with(query, &mut store), expected);
        store.reply_limit = Some(expected.len() - 1);
        assert_eq!(
            run_sql_with(query, &mut store),
            crate::mlir::REPLY_TOO_LARGE
        );
    }
}

#[test]
fn hidden_order_keys_follow_live_rows_without_widening_the_reply() {
    let mut store = jobs();
    let first = "select id from jobs where zone=1 and done is null
                 order by priority fetch first 1 rows only";
    let (rows, visits) = prepared(&mut store, &[first]);
    assert_eq!(rows, ["1 rows selected.\nID\n4.000000000000000\n"]);
    assert_eq!(visits, 5);
    let (rows, _) = prepared(
        &mut store,
        &[
            "update jobs set priority=0 where zone=1 and id=61",
            first,
            "select id from jobs order by priority, id desc fetch first 1 rows only",
        ],
    );
    assert_eq!(rows[1], "1 rows selected.\nID\n61.000000000000000\n");
    assert_eq!(rows[2], rows[1]);
    store.reply_limit = Some(rows[1].len());
    assert_eq!(run_sql_with(first, &mut store), rows[1]);
    let wide = format!(
        "select {} from jobs where zone=1 order by priority fetch first 1 rows only",
        ["id"; super::MAX_COLUMNS].join(",")
    );
    store.reply_limit = None;
    let (rows, _) = prepared(&mut store, &[&wide]);
    assert_eq!(
        rows[0].lines().nth(1).unwrap(),
        ["ID"; super::MAX_COLUMNS].join(" | ")
    );
}

#[test]
fn native_read_uses_the_bound_projection_in_place() {
    let mut store = jobs();
    for query in [
        "select id,priority from jobs where zone=1 and id=4",
        FIRST,
    ] {
        let parsed = parse_batch(&[query], 1).unwrap();
        let mut plan = super::Plan::bind(&parsed[0], &store).unwrap();
        let table = store.db.table("jobs").unwrap();
        let schema = crate::sql::RowCtx::new(&table.cols, &[], &[]);
        plan.prepare(&schema).unwrap();
        let slots = plan.slots.as_ptr();
        LAST_SLOTS.set(std::ptr::null());
        let mut text = super::ReplyText::new(None);
        plan.reply_into(&mut store, &mut Vec::new(), &mut text)
            .unwrap();
        assert_eq!(text.finish(), reply(4, 2));
        assert_eq!(LAST_SLOTS.get(), slots, "{query} copied its projection");
    }
}
