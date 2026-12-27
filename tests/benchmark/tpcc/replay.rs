mod canonical;
#[cfg(cost_probe)]
mod costs;
use oracle_rust::{
    sql::{
        batch::{Batch, ReplyBuffers},
        exec_stmt,
        lexer::Lexer,
        parser::Parser,
        run_sql_with,
    },
    store::Store,
};
use std::{fs, time::Instant};

fn check(name: &str, actual: &str) {
    let expected = fs::read_to_string(name).unwrap();
    if expected != actual {
        let at = expected
            .bytes()
            .zip(actual.bytes())
            .take_while(|(a, b)| a == b)
            .count();
        panic!("{name} mismatch at byte {at}");
    }
}

fn main() {
    let mode = std::env::args().nth(1).unwrap();
    #[cfg(cost_probe)]
    if mode == "rows" {
        return costs::rows::run();
    }
    let mut store = Store::memory();
    for sql in fs::read_to_string("load.sql").unwrap().lines() {
        let output = run_sql_with(sql, &mut store);
        assert!(!output.starts_with("ORA-"), "{output}");
    }
    check("initial.tsv", &canonical::snapshot(&store));
    let workload = fs::read_to_string("workload.sql").unwrap();
    let sql: Vec<_> = workload.lines().collect();
    // One optional order-line read per OrderStatus request. The number of
    // writes and all other reads are fixed by the five driver phases.
    const WRITES: usize = 2300;
    const REQUIRED_READS: usize = 2500;
    const STATUS_REQUESTS: usize = 100;
    let reads = fs::read_to_string("reads.expected")
        .unwrap()
        .lines()
        .count();
    assert!(
        (REQUIRED_READS..=REQUIRED_READS + STATUS_REQUESTS).contains(&reads),
        "read count mismatch"
    );
    assert_eq!(sql.len(), WRITES + reads, "statement count mismatch");
    let mut buffers = ReplyBuffers::default();
    let mut owned = Vec::new();
    let prepare_start = Instant::now();
    let workers = mode
        .strip_prefix("batch-")
        .map(|n| n.parse::<usize>().unwrap());
    #[cfg(cost_probe)]
    let sample = costs::Sample::start("parse", sql.len(), 1);
    let parsed = match mode.as_str() {
        "text" | "export" => None,
        _ if workers.is_some() => {
            Some(oracle_rust::sql::batch::parse_batch(&sql, workers.unwrap()).unwrap())
        }
        "parsed" => Some(
            sql.iter()
                .map(|s| Parser::new(Lexer::new(s).tokens()).parse())
                .collect::<Vec<_>>(),
        ),
        _ => panic!("expected text, export, parsed or batch-N"),
    };
    #[cfg(cost_probe)]
    sample.finish();
    #[cfg(cost_probe)]
    let sample = costs::Sample::start("bind", sql.len(), 1);
    let batch = workers.map(|n| {
        let plan = Batch::prepare_executable(&mut store, parsed.as_ref().unwrap(), n).unwrap();
        assert_eq!(plan.workers(), n);
        assert_eq!(plan.prebound_statements(), sql.len());
        plan
    });
    let prepare = prepare_start.elapsed();
    #[cfg(cost_probe)]
    sample.finish();
    #[cfg(cost_probe)]
    let sample = costs::Sample::start("execute", sql.len(), 1);
    let start = Instant::now();
    let outputs = if let Some(plan) = batch {
        plan.execute_into(&mut buffers).unwrap()
    } else {
        owned.reserve(sql.len());
        if let Some(statements) = parsed.as_ref() {
            for stmt in statements {
                owned.push(exec_stmt(stmt, &mut store));
            }
        } else {
            for statement in &sql {
                owned.push(run_sql_with(statement, &mut store));
            }
        }
        owned.iter().map(String::as_str).collect()
    };
    let elapsed = start.elapsed();
    #[cfg(cost_probe)]
    sample.finish();
    let mut reads = String::new();
    for (statement, output) in sql.iter().zip(&outputs) {
        assert!(!output.starts_with("ORA-"), "{output}");
        if statement.starts_with("SELECT ") {
            canonical::read(&mut reads, output);
        }
    }
    check("reads.expected", &reads);
    check("final.expected", &canonical::snapshot(&store));
    if workers.is_some() {
        check("replies.expected", &format!("{}\n", outputs.join("\n")));
    }
    if mode == "export" {
        // Dedicated untimed control for the durable CLI. Compare even
        // affected-row counts, column headers and exact numeric formatting.
        fs::write("replies.expected", format!("{}\n", outputs.join("\n"))).unwrap();
        let queries: Vec<_> = store
            .db
            .tables
            .iter()
            .map(|table| format!("select * from {}", table.name))
            .collect();
        let mut expected = String::new();
        for query in &queries {
            let out = run_sql_with(query, &mut store);
            assert!(!out.starts_with("ORA-"), "{out}");
            expected.push_str(&out);
            expected.push('\n');
        }
        fs::write("tables.sql", format!("{}\n", queries.join("\n"))).unwrap();
        fs::write("tables.expected", expected).unwrap();
        return;
    }
    // Text and parse-only runs are correctness controls. Only publish
    // rates for complete executable plans after checking every result.
    let Some(workers) = workers else {
        println!("verified {mode}");
        return;
    };
    println!(
        "sql-prepared-{workers} prepare_ns={} elapsed_ns={} ops_s={:.2}",
        prepare.as_nanos(),
        elapsed.as_nanos(),
        600.0 / elapsed.as_secs_f64()
    );
}
