use super::*;
use crate::sql::run_sql_with;

fn fixture() -> Store {
    let mut store = Store::memory();
    for name in ["T", "U"] {
        let ddl = format!("create table {name} (id number, v number)");
        assert_eq!(
            run_sql_with(&ddl, &mut store),
            format!("Table {name} created")
        );
        store.db.table_mut(name).unwrap().rows = (0..MIN_ROWS as i64)
            .map(|i| vec![Value::Int(i), Value::Int(i + 1)])
            .collect();
    }
    store
}

fn allocation(store: &Store) -> *const Table {
    Arc::as_ptr(store.db.version("t").unwrap())
}

#[test]
fn exclusive_update_and_append_reuse_the_table() {
    for indexed in [true, false] {
        let mut store = fixture();
        if indexed {
            assert!(store.distinct_numeric_column("t", 0));
            assert!(store.distinct_numeric_column("t", 1));
            assert!(store.distinct_numeric_column("u", 1));
        }
        let before = allocation(&store);
        let mut undo = Undo::default();
        undo.changes.push(Replacement::Cell {
            row: 0,
            column: 1,
            value: Value::Int(2),
        });
        store.replace_rows(0, &mut undo);
        let after_update = allocation(&store);
        store.append_rows("t", vec![vec![Value::Int(0), Value::Int(19)]]);
        assert_eq!(
            (before, before),
            (after_update, allocation(&store)),
            "indexed={indexed}"
        );
        assert!(!store.distinct_numeric_column("t", 0));
        assert!(!store.distinct_numeric_column("t", 1));
        assert!(store.distinct_numeric_column("u", 1));
    }
}

#[test]
fn outside_versions_keep_snapshot_and_weak_semantics() {
    let mut store = fixture();
    assert!(store.distinct_numeric_column("t", 0));
    let observer = Arc::downgrade(store.db.version("t").unwrap());
    let update = "update t set v=77 where id=1";
    assert_eq!(run_sql_with(update, &mut store), "1 row updated");
    assert!(observer.upgrade().is_none());
    let before = allocation(&store);
    store.begin();
    let change = "update t set id=0 where id=1";
    assert_eq!(run_sql_with(change, &mut store), "1 row updated");
    assert_ne!(before, allocation(&store));
    assert!(!store.distinct_numeric_column("t", 0));
    store.savepoint("a");
    let insert = "insert into t values (99,7)";
    assert_eq!(run_sql_with(insert, &mut store), "1 row inserted");
    assert!(store.rollback_to_savepoint("a"));
    assert_eq!(store.db.table("t").unwrap().rows.len(), MIN_ROWS);
    assert!(!store.distinct_numeric_column("t", 0));
    store.rollback().unwrap();
    assert_eq!(before, allocation(&store));
    assert!(store.distinct_numeric_column("t", 0));
    assert!(matches!(
        store.db.table("t").unwrap().rows[1][1],
        Value::Int(77)
    ));
}

#[test]
fn cached_probes_create_tokens_only_for_new_versions() {
    let mut store = fixture();
    PROBE_TOKENS.with(|n| n.set(0));
    for _ in 0..64 {
        assert!(store.distinct_numeric_column("t", 0));
    }
    assert_eq!(PROBE_TOKENS.with(|n| n.get()), 1);
    assert_eq!(Arc::weak_count(store.db.version("t").unwrap()), 1);
    store.begin();
    store.db.table_mut("t").unwrap().rows[1][0] = Value::Int(0);
    for _ in 0..8 {
        assert!(!store.distinct_numeric_column("t", 0));
    }
    assert_eq!(PROBE_TOKENS.with(|n| n.get()), 2);
    assert_eq!(store.lookups.indexes.len(), 2);
    store.rollback().unwrap();
    assert!(store.distinct_numeric_column("t", 0));
    assert_eq!(store.lookups.indexes.len(), 1, "stale snapshot retained");
    assert_eq!(PROBE_TOKENS.with(|n| n.get()), 2);
    assert!(store.distinct_numeric_column("t", 1));
    assert_eq!(PROBE_TOKENS.with(|n| n.get()), 3);
    assert!(!store.distinct_numeric_column("t", 17));
    assert_eq!(PROBE_TOKENS.with(|n| n.get()), 3, "failed build");
}

#[test]
fn group_order_proofs_are_bounded_and_version_local() {
    let mut store = fixture();
    let rows = &mut store.db.table_mut("t").unwrap().rows;
    rows.clear();
    // Exceed the per-index proof cap with individually sorted groups.
    const GROUPS: i64 = 40;
    for group in 0..GROUPS {
        for value in 0..MIN_ROWS as i64 {
            rows.push(vec![Value::Int(group), Value::Int(value)]);
        }
    }
    let first =
        |group| format!("select v from t where id={group} order by v fetch first 1 rows only");
    let zero = "1 rows selected.\nV\n0.000000000000000\n";
    for group in 0..GROUPS {
        assert_eq!(run_sql_with(&first(group), &mut store), zero);
    }
    assert_eq!(store.lookups.indexes.len(), 1);
    assert_eq!(store.lookups.indexes[0].ordered.len(), 32);

    store.begin();
    let last = MIN_ROWS - 1;
    let mut undo = Undo::default();
    undo.changes
        .push(Replacement::Row(last, vec![Value::Int(0), Value::Int(-1)]));
    store.replace_rows(0, &mut undo);
    assert!(store.lookups.indexes[0].ordered.is_empty());
    let negative = "1 rows selected.\nV\n-1.000000000000000\n";
    assert_eq!(run_sql_with(&first(0), &mut store), negative);
    assert!(store.lookups.indexes[0].ordered.is_empty());
    store.rollback().unwrap();
    assert_eq!(run_sql_with(&first(0), &mut store), zero);
    assert_eq!(store.lookups.indexes[0].ordered.len(), 1);
    // An external edit bypasses detach. The Weak version must still expire.
    store.db.table_mut("t").unwrap().rows[last][1] = Value::Int(-1);
    assert_eq!(run_sql_with(&first(0), &mut store), negative);
}

#[test]
fn prepared_write_group_reuses_one_index_without_version_tokens() {
    use crate::sql::batch::{parse_batch, Batch};
    let mut store = fixture();
    let statements = parse_batch(
        &[
            "select v from t where id=7",
            "update t set v=v+1 where id=7",
            "update t set v=v+1 where id=7",
            "select v from t where id=7",
        ],
        1,
    )
    .unwrap();
    for strict in [false, true] {
        let observer = Arc::downgrade(store.db.version("t").unwrap());
        let plan = if strict {
            Batch::prepare_executable(&mut store, &statements, 1)
        } else {
            Batch::prepare(&mut store, &statements, 1)
        }
        .unwrap();
        PROBE_TOKENS.set(0);
        INDEX_BUILDS.set(0);
        let replies = plan.execute().unwrap();
        assert!(observer.upgrade().is_none());
        assert_eq!(replies[1..3], ["1 row updated"; 2]);
        let expected = if strict { 12 } else { 10 };
        assert_eq!(
            replies[3],
            format!("1 rows selected.\nV\n{expected}.000000000000000\n")
        );
        assert_eq!(INDEX_BUILDS.get(), 1);
        assert_eq!(PROBE_TOKENS.get(), usize::from(!strict), "strict={strict}");
    }
}
