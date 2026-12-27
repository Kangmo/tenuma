use super::canonical;
use oracle_rust::store::Store;
use std::{cell::RefCell, fs};

#[derive(Default)]
struct Trace {
    active: bool,
    sql: String,
    requests: String,
    reads: String,
    reply_bytes: usize,
    boundaries: String,
}

thread_local! {static TRACE: RefCell<Trace> = RefCell::default();}

pub fn start(store: &Store) {
    fs::write("initial.tsv", canonical::snapshot(store)).unwrap();
    TRACE.with_borrow_mut(|trace| {
        fs::write("load.sql", std::mem::take(&mut trace.sql)).unwrap();
        trace.active = true;
    });
}

pub fn statement(sql: &str, output: &str) {
    assert!(
        !output.starts_with("ORA-") && !sql.contains('\n'),
        "{output}"
    );
    TRACE.with_borrow_mut(|trace| {
        trace.sql.push_str(sql);
        trace.sql.push('\n');
        if !trace.active {
            return;
        }
        // Match replay export's newline after every complete SQL reply.
        trace.reply_bytes += output.len() + 1;
        if sql.starts_with("SELECT ") {
            canonical::read(&mut trace.reads, output);
        }
    });
}

pub fn end_transaction() {
    use std::fmt::Write;
    TRACE.with_borrow_mut(|trace| {
        writeln!(
            trace.boundaries,
            "{}\t{}",
            trace.sql.len(),
            trace.reply_bytes
        )
        .unwrap();
    });
}

pub fn request(request: String) {
    TRACE.with_borrow_mut(|trace| {
        trace.requests.push_str(&request);
        trace.requests.push('\n');
    });
}

pub fn finish(store: &Store) {
    fs::write("final.expected", canonical::snapshot(store)).unwrap();
    TRACE.with_borrow(|trace| {
        fs::write("workload.sql", &trace.sql).unwrap();
        fs::write("requests", &trace.requests).unwrap();
        fs::write("transactions.tsv", &trace.boundaries).unwrap();
        fs::write("reads.expected", &trace.reads).unwrap();
    });
}
