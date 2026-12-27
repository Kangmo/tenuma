// This integration binary runs one test so allocator counts cannot include
// another query running in parallel. Count allocations, never elapsed time.
use oracle_rust::{sql::run_sql_with, store::Store};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Meter;
static REQUESTED: AtomicUsize = AtomicUsize::new(0);

// SAFETY: forward every allocation and deallocation unchanged to System.
// The counter uses no allocator and never dereferences an application pointer.
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        REQUESTED.fetch_add(layout.size(), Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Meter = Meter;

#[test]
fn resident_queries_skip_unused_payloads_and_repeated_constant_lists() {
    let mut db = Store::memory();
    let mut run = |sql: &str| {
        let before = REQUESTED.load(Relaxed);
        let output = run_sql_with(sql, &mut db);
        let bytes = REQUESTED.load(Relaxed) - before;
        assert!(!output.starts_with("ORA-"), "{output}");
        (output, bytes)
    };
    run("create table t(id int, v int, payload varchar2(4096))");
    run("create table keys(id int)");
    let payload = "a".repeat(4096);
    for i in 1..=512 {
        run(&format!("insert into t values({i},2,'{payload}')"));
        run(&format!("insert into keys values({i})"));
    }
    let (agg, group) = run("select sum(id*v), count(*), avg(v) from t");
    assert!(
        agg.contains("262656.") && agg.contains("512") && agg.contains("2.0000"),
        "{agg}"
    );
    let (ids, project) = run("select id from t");
    assert!(ids.starts_with("512 rows"));
    let (joined, join) = run("select count(*) from t join keys using(id)");
    assert!(joined.trim().ends_with("512"), "{joined}");
    let (included, membership) = run("select count(*) from t where id in (select id from keys)");
    assert_eq!(included, joined);
    // Even one extra copy of all payloads would cost 2 MiB. Rebuilding
    // a 512-element interpreter frame per scanned row costs over 6 MiB.
    const ONE_MIB: usize = 1024 * 1024;
    let (result, filter) = run("select count(*) from t where payload between 'a' and 'z' and v=2");
    assert_eq!(result, joined);
    let requested = [group, project, join, membership, filter];
    assert!(
        requested.iter().all(|n| *n < ONE_MIB),
        "requested {requested:?}"
    );
}
