use super::Sample;
use oracle_rust::{
    mlir::{format_result, select_rows},
    sql::{
        ast::{Statement, Value},
        batch::{Batch, ReplyBuffers},
        exec_stmt,
        lexer::Lexer,
        parser::Parser,
        run_sql_with,
    },
    store::Store,
};
use std::hint::black_box;

fn parse(sql: &str) -> Statement {
    Parser::new(Lexer::new(sql).tokens()).parse()
}

fn fixture(size: usize, key: bool) -> Store {
    let mut store = Store::memory();
    let constraint = if key { "primary key" } else { "" };
    let ddl = format!("create table probe(id number {constraint}, qty number, label varchar2(32))");
    assert!(!run_sql_with(&ddl, &mut store).starts_with("ORA-"));
    let data = (0..size)
        .map(|id| format!("({id},1,'fixed width payload')"))
        .collect::<Vec<_>>()
        .join(",");
    let result = run_sql_with(&format!("insert into probe values {data}"), &mut store);
    let suffix = if size == 1 { "" } else { "s" };
    assert_eq!(result, format!("{size} row{suffix} inserted"));
    store
}

fn measure<T>(phase: &str, size: usize, reps: usize, mut operation: impl FnMut() -> T) {
    black_box(operation());
    let sample = Sample::start(phase, size, reps);
    for _ in 0..reps {
        black_box(operation());
    }
    sample.finish();
}

fn mutations(
    store: &mut Store,
    phase: &str,
    size: usize,
    reps: usize,
    condition: &str,
    hits: usize,
) {
    let stmt = parse(&format!("update probe set qty=qty+1 where {condition}"));
    let suffix = if hits == 1 { "" } else { "s" };
    assert_eq!(
        exec_stmt(&stmt, store),
        format!("{hits} row{suffix} updated")
    );
    measure(phase, size, reps, || exec_stmt(&stmt, store));
}

// Prepare one worker with repeated sites. Measure only execution, including
// all output and scratch. Time reuse and final ownership separately.
fn prepared_projection(store: &mut Store, size: usize, phase: &str, suffix: &str) {
    const STATEMENTS: usize = 16;
    let query = format!("select id,label from probe where qty>=0{suffix}");
    let statements: Vec<_> = (0..STATEMENTS).map(|_| parse(&query)).collect();
    let expected = exec_stmt(&statements[0], store);
    assert!(expected.contains("fixed width payload"));
    let mut buffers = ReplyBuffers::default();
    let plan = Batch::prepare_executable(store, &statements, 1).unwrap();
    let sample = Sample::start(phase, size, STATEMENTS);
    let replies = plan.execute_into(&mut buffers).unwrap();
    sample.finish();
    assert_eq!(replies.len(), STATEMENTS);
    assert!(replies.iter().all(|reply| *reply == expected));
    if suffix.is_empty() {
        let plan = Batch::prepare_executable(store, &statements, 1).unwrap();
        let sample = Sample::start("prepared_reuse", size, STATEMENTS);
        let replies = plan.execute_into(&mut buffers).unwrap();
        sample.finish();
        let sample = Sample::start("materialize", size, STATEMENTS);
        let owned: Vec<_> = replies.into_iter().map(str::to_owned).collect();
        sample.finish();
        assert_eq!(owned, vec![expected; STATEMENTS]);
    }
}

// Include the first build against a fresh version. Both shapes have the
// same number of statements and return one count per lookup.
fn prepared_lookups(size: usize, repeats: usize, phase: &str) {
    const STATEMENTS: usize = 16;
    let mut store = fixture(size, false);
    let distinct = size / repeats;
    for (position, row) in store
        .db
        .table_mut("probe")
        .unwrap()
        .rows
        .iter_mut()
        .enumerate()
    {
        row[0] = Value::Int((position % distinct) as i64);
    }
    let statements: Vec<_> = (0..STATEMENTS)
        .map(|i| {
            parse(&format!(
                "select count(*) from probe where id={}",
                i * distinct / STATEMENTS
            ))
        })
        .collect();
    let mut buffers = ReplyBuffers::default();
    let plan = Batch::prepare_executable(&mut store, &statements, 1).unwrap();
    let sample = Sample::start(phase, size, STATEMENTS);
    let replies = plan.execute_into(&mut buffers).unwrap();
    sample.finish();
    assert_eq!(
        replies,
        vec![format!("1 rows selected.\nCOUNT(*)\n{repeats}\n"); STATEMENTS]
    );
}

// Vary statement count independently of initial table size. Each cycle
// appends consecutive keys and returns single, empty and plural counts.
fn prepared_replies(size: usize) {
    const INITIAL: usize = 64;
    let mut store = fixture(INITIAL, false);
    let mut statements = Vec::with_capacity(size);
    let mut expected = Vec::with_capacity(size);
    for cycle in 0..size / 4 {
        let id = INITIAL + cycle;
        statements.push(parse(&format!("insert into probe values(+{id},-1,'new')")));
        statements.push(parse("update probe set qty=qty+1 where id=0"));
        statements.push(parse("update probe set qty=qty+1 where id=-1"));
        statements.push(parse("update probe set qty=qty+1 where id<5"));
        expected.extend([
            "1 row inserted",
            "1 row updated",
            "0 rows updated",
            "5 rows updated",
        ]);
    }
    assert_eq!(statements.len(), size);
    let mut buffers = ReplyBuffers::default();
    let plan = Batch::prepare_executable(&mut store, &statements, 1).unwrap();
    let sample = Sample::start("prepared_replies", size, size);
    let replies = plan.execute_into(&mut buffers).unwrap();
    sample.finish();
    assert_eq!(replies, expected);
    let rows = &store.db.table("probe").unwrap().rows;
    assert_eq!(rows.len(), INITIAL + size / 4);
    for (position, row) in rows.iter().enumerate() {
        let changes = usize::from(position < 5) + usize::from(position == 0);
        let qty = match row[1] {
            Value::Int(n) => n as f64,
            Value::Float(n) => n,
            _ => panic!("expected numeric quantity at {position}"),
        };
        let initial_qty = if position < INITIAL { 1.0 } else { -1.0 };
        assert_eq!(qty, initial_qty + (changes * (size / 4)) as f64);
    }
}

// One fixed row isolates repeated write staging from index construction
// and variable cardinality. Both assignments read the same old image.
fn prepared_points(size: usize) {
    let mut store = fixture(1, false);
    let statement = parse("update probe set qty=qty+1,id=qty where id>=0");
    let statements = vec![statement; size];
    let mut buffers = ReplyBuffers::default();
    let plan = Batch::prepare_executable(&mut store, &statements, 1).unwrap();
    let sample = Sample::start("prepared_points", size, size);
    let replies = plan.execute_into(&mut buffers).unwrap();
    sample.finish();
    assert_eq!(replies, vec!["1 row updated"; size]);
    let row = &store.db.table("probe").unwrap().rows[0];
    assert_eq!(row[0].to_text().parse::<f64>().unwrap(), size as f64);
    assert_eq!(row[1].to_text().parse::<f64>().unwrap(), (size + 1) as f64);
}

fn prepared_updates(store: &mut Store, size: usize) {
    const STATEMENTS: usize = 16;
    let updates: Vec<_> = (0..STATEMENTS)
        .map(|_| parse("update probe set qty=qty+1 where qty>=0"))
        .collect();
    let mut buffers = ReplyBuffers::default();
    let plan = Batch::prepare_executable(store, &updates, 1).unwrap();
    let sample = Sample::start("prepared_update", size, STATEMENTS);
    let replies = plan.execute_into(&mut buffers).unwrap();
    sample.finish();
    assert_eq!(replies, vec![format!("{size} rows updated"); STATEMENTS]);
    let rows = &store.db.table("probe").unwrap().rows;
    assert_eq!(rows.len(), size);
    for row in rows {
        assert!(matches!(row[1], Value::Int(17) | Value::Float(17.0)));
        assert_eq!(row[2].to_text(), "fixed width payload");
    }
}

pub fn run() {
    // Exact allocator oracle including zero fill and growth.
    let sample = Sample::start("control", 1, 1);
    let mut bytes = black_box(vec![0u8; 8]);
    bytes.reserve_exact(24);
    black_box(Vec::<u8>::with_capacity(16));
    drop(black_box(bytes));
    sample.finish();

    for size in [64, 256, 1024] {
        prepared_points(size);
        prepared_replies(size);
        prepared_lookups(size, 1, "prepared_dense");
        prepared_lookups(size, 4, "prepared_groups");
        let reps = 65536 / size;
        let mut store = fixture(size, false);
        for (phase, column) in [("count", "count(*)"), ("project", "qty"), ("text", "label")] {
            let stmt = parse(&format!("select {column} from probe where qty>=0"));
            let (cols, rows) = select_rows(&mut store, &stmt).unwrap();
            if phase == "count" {
                assert!(matches!(rows[0][0], Value::Int(n) if n == size as i64));
            } else {
                assert_eq!(rows.len(), size);
            }
            measure(phase, size, reps, || {
                select_rows(&mut store, &stmt).unwrap()
            });
            if phase == "text" {
                assert_eq!(exec_stmt(&stmt, &mut store), format_result(&cols, &rows));
                measure("single_text", size, reps, || exec_stmt(&stmt, &mut store));
            }
            if phase == "project" {
                measure("format", size, reps, || format_result(&cols, &rows));
            }
        }
        prepared_projection(&mut store, size, "prepared_project", "");
        prepared_projection(
            &mut store,
            size,
            "prepared_first",
            " order by id desc fetch first 1 rows only",
        );
        prepared_updates(&mut store, size);
        mutations(&mut store, "update_none", size, reps, "qty<0", 0);
        mutations(&mut store, "update_all", size, reps, "qty>=0", size);
        let mut keyed = fixture(size, true);
        mutations(&mut keyed, "update_one", size, 128, "id=2", 1);
        mutations(&mut keyed, "update_key", size, 4, "qty>=0", size);
    }
}
