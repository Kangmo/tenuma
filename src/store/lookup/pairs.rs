use super::*;
use crate::sql::{ast::Statement, batch::parse_batch, run_sql_with};

fn lines() -> Store {
    let mut store = Store::memory();
    let ddl = "create table lines(id number, region number, seq number, qty number)";
    assert_eq!(run_sql_with(ddl, &mut store), "Table LINES created");
    let table = store.db.table_mut("lines").unwrap();
    for region in 1..=4 {
        for id in 1..=8 {
            for seq in 1..=3 {
                let cells = [id, region, seq, region * 100 + id * 10 + seq];
                table.rows.push(cells.map(Value::Int).into());
            }
        }
    }
    store
}

fn bind(store: &Store, condition: &str) -> Option<Probe> {
    let sql = format!("select seq from lines where {condition}");
    let statements = parse_batch(&[&sql], 1).unwrap();
    let Statement::Select { where_expr, .. } = &statements[0] else {
        panic!("expected a query");
    };
    Probe::bind(store.db.table("lines").unwrap(), where_expr.as_ref()?)
}

fn hits(store: &mut Store, probe: &Probe) -> Vec<usize> {
    let table = store.db.version("lines").unwrap();
    let hits = store.lookups.probe(table, Some(probe)).unwrap();
    positions(0, Some(hits)).collect()
}

#[test]
fn repeated_pairs_return_only_their_own_positions_in_source_order() {
    let mut store = lines();
    for condition in [
        "id=3 and region=2",
        "3=lines.id and 2=lines.region",
        "region=2 and id=3",
        "id=3 and id=3 and region=2 and qty>230",
    ] {
        let probe = bind(&store, condition).unwrap();
        assert_eq!(hits(&mut store, &probe), &[30, 31, 32], "{condition}");
    }
    for condition in [
        "id=9 and region=1",
        "id=3 and region=0",
        "id=3.5 and region=2",
    ] {
        let probe = bind(&store, condition).unwrap();
        assert!(hits(&mut store, &probe).is_empty());
    }
    assert!(!store.distinct_numeric_column("lines", 0));
    let single = bind(&store, "id=3").unwrap();
    assert_eq!(hits(&mut store, &single).len(), 12);
    assert!(bind(&store, "id=3 and region=2 and rownum=1").is_none());
    assert!(bind(&store, "id=3 and (region=2 or region=4)").is_none());
}

#[test]
fn paired_lookup_follows_writes_append_and_snapshot_restore() {
    let mut store = lines();
    let probe = bind(&store, "id=3 and region=2").unwrap();
    assert_eq!(hits(&mut store, &probe), &[30, 31, 32]);
    store.begin();
    for (sql, expected) in [
        (
            "update lines set qty=1 where id=3 and region=2",
            "3 rows updated",
        ),
        (
            "update lines set region=2 where id=3 and region=1 and seq=2",
            "1 row updated",
        ),
        (
            "update lines set id=4 where id=3 and region=2 and seq=3",
            "1 row updated",
        ),
    ] {
        assert_eq!(run_sql_with(sql, &mut store), expected);
    }
    assert_eq!(hits(&mut store, &probe), &[7, 30, 31]);
    assert_eq!(
        run_sql_with("insert into lines values(3,2,4,999)", &mut store),
        "1 row inserted"
    );
    let count = "select count(*) from lines where id=3 and region=2";
    assert!(run_sql_with(count, &mut store).ends_with("\n4\n"));
    store.rollback().unwrap();
    assert_eq!(hits(&mut store, &probe), &[30, 31, 32]);
    assert!(run_sql_with(count, &mut store).ends_with("\n3\n"));
}

#[test]
fn complete_pairs_do_not_prove_unique_individual_columns() {
    let mut store = lines();
    let table = store.db.table_mut("lines").unwrap();
    for (position, row) in table.rows.iter_mut().enumerate() {
        row[0] = Value::Int((position % 12) as i64);
        row[1] = Value::Int((position / 12) as i64);
    }
    table.rows[0][1] = Value::Float(-0.0);
    let probe = bind(&store, "id=0 and region=0").unwrap();
    assert_eq!(hits(&mut store, &probe), &[0]);
    assert!(!store.distinct_numeric_column("lines", 0));
    assert!(!store.distinct_numeric_column("lines", 1));
}

#[test]
fn sparse_or_unproven_second_keys_preserve_primary_candidates() {
    for value in [
        Value::Null,
        Value::Float(f64::NAN),
        Value::Float(1.25),
        Value::Int(i64::MAX),
        Value::Int(i32::MIN as i64),
        Value::Text("2".into()),
    ] {
        let mut store = lines();
        store.db.table_mut("lines").unwrap().rows[30][1] = value;
        let probe = bind(&store, "id=3 and region=2").unwrap();
        assert_eq!(hits(&mut store, &probe).len(), 12);
    }
}

#[test]
fn compact_pairs_match_scans_at_signed_bounds_and_reject_overflow() {
    let mut store = lines();
    let table = store.db.table_mut("lines").unwrap();
    for (i, row) in table.rows.iter_mut().enumerate() {
        row[0] = Value::Int(i64::from(i32::MIN) + (i % 7) as i64);
        row[1] = Value::Int(i64::from(i32::MAX) - (i % 5) as i64);
    }
    let (grid, mut buckets) = Grid::build(&table.rows, 0, 1).unwrap();
    let grid = grid.expect("two distinct coordinates");
    for x in -1..=7 {
        for y in -1..=5 {
            let first = (f64::from(i32::MIN) + f64::from(x)).to_bits();
            let second = (f64::from(i32::MAX) - f64::from(y)).to_bits();
            let expected: Vec<_> = table
                .rows
                .iter()
                .enumerate()
                .filter_map(|(i, row)| {
                    (row[0].numeric_key() == Some(first) && row[1].numeric_key() == Some(second))
                        .then_some(i)
                })
                .collect();
            let actual = grid
                .offset(first, second)
                .and_then(|slot| buckets.get_offset(slot));
            assert_eq!(positions(0, actual).collect::<Vec<_>>(), expected);
        }
    }
    table.rows[1][0] = Value::Int(i64::from(i32::MAX));
    table.rows[1][1] = Value::Int(i64::from(i32::MIN));
    assert!(Grid::build(&table.rows, 0, 1).is_none());
    table.rows[1].truncate(1);
    assert!(Grid::build(&table.rows, 0, 1).is_none());
}

#[test]
fn grid_lookahead_preserves_short_rows_and_the_last_group() {
    const PRIMARY: usize = 7;
    for count in [2, 7, 8, 9, 16, 17, 65, 129] {
        let mut rows = Vec::new();
        for position in 0..count {
            let mut row = vec![Value::Null; PRIMARY + 1];
            row[0] = Value::Int((position % 2) as i64);
            row[PRIMARY] = Value::Int(-2);
            rows.push(row);
        }
        let (grid, mut buckets) = Grid::build(&rows, PRIMARY, 0).unwrap();
        let grid = grid.expect("two distinct coordinates");
        for group in 0..2 {
            let slot = grid
                .offset((-2f64).to_bits(), (group as f64).to_bits())
                .unwrap();
            let expected: Vec<_> = (group..count).step_by(2).collect();
            assert_eq!(
                positions(0, Some(buckets.get_offset(slot).unwrap())).collect::<Vec<_>>(),
                expected
            );
        }
        rows.last_mut().unwrap().truncate(1);
        assert!(Grid::build(&rows, PRIMARY, 0).is_none());
        assert!(Grid::build(&rows, 0, PRIMARY).is_none());
        rows.last_mut().unwrap().clear();
        assert!(Grid::build(&rows, PRIMARY, 0).is_none());
    }
}

#[test]
fn adjacent_pairs_need_no_per_row_directory_but_split_pairs_do() {
    let mut rows: Vec<_> = [(2, 2, 2), (-1, 1, 1), (1, 1, 4), (2, 1, 2)]
        .into_iter()
        .flat_map(|(id, region, count)| {
            std::iter::repeat_n(vec![Value::Int(id), Value::Int(region)], count)
        })
        .collect();
    let (grid, mut buckets) = Grid::build(&rows, 0, 1).unwrap();
    let grid = grid.expect("two distinct coordinates");
    assert_eq!(buckets.len(), 4);
    let key = |grid: &Grid| grid.offset(1f64.to_bits(), 1f64.to_bits()).unwrap();
    assert!(matches!(
        buckets.get_offset(key(&grid)),
        Some(Hits::Run { start: 3, len: 4 })
    ));
    assert!(buckets
        .get_offset(grid.offset(0f64.to_bits(), 2f64.to_bits()).unwrap())
        .is_none());
    assert!(buckets.get_offset(usize::MAX).is_none());
    assert!(matches!(buckets, Buckets::Runs { .. }));

    rows.push(rows[3].clone());
    let (grid, mut buckets) = Grid::build(&rows, 0, 1).unwrap();
    let grid = grid.expect("two distinct coordinates");
    assert!(matches!(buckets, Buckets::Grouped { .. }));
    let group = buckets.get_offset(key(&grid)).unwrap();
    assert_eq!(
        positions(0, Some(group)).collect::<Vec<_>>(),
        [3, 4, 5, 6, 9]
    );
}

#[test]
fn constant_coordinate_finishes_primary_buckets_from_the_gather() {
    for keys in [
        [-3, -2, -1, 0, 1, 2, 3, 4],
        [-1, -2, -1, 0, 1, 0, -1, -2],
        [i32::MAX; 8],
        [i32::MIN; 8],
    ] {
        let rows: Vec<_> = keys
            .iter()
            .map(|&key| {
                let value = if key == 0 {
                    Value::Float(-0.0)
                } else {
                    Value::Int(i64::from(key))
                };
                vec![value, Value::Float(-0.0)]
            })
            .collect();
        let (grid, mut buckets) = Grid::build(&rows, 0, 1)
            .expect("constant second coordinate discarded the gathered primary keys");
        assert!(grid.is_none());
        let mut reference = Buckets::build(&rows, 0).unwrap();
        assert_eq!(buckets.len(), reference.len());
        for key in keys.into_iter().chain([0, 42, i32::MIN, i32::MAX]) {
            let key = f64::from(key).to_bits();
            assert_eq!(buckets.get(key), reference.get(key));
        }
        assert_eq!(matches!(buckets, Buckets::Direct { .. }), keys[0] == -3);
    }
}

#[test]
fn constant_coordinate_keeps_primary_limits_and_residuals() {
    let mut store = lines();
    let rows = &mut store.db.table_mut("lines").unwrap().rows;
    for row in rows.iter_mut() {
        row[1] = Value::Int(1);
    }
    let count = "select count(*) from lines where id=3 and region=2";
    assert!(run_sql_with(count, &mut store).ends_with("\n0\n"));
    assert!(store.lookups.indexes[0].grid.is_none());
    store.begin();
    for (sql, expected) in [
        (
            "update lines set qty=77 where id=3 and region=1",
            "12 rows updated",
        ),
        (
            "update lines set region=2 where id=3 and seq=1",
            "4 rows updated",
        ),
        ("insert into lines values(3,2,4,111)", "1 row inserted"),
        (
            "update lines set id=4 where id=3 and region=2 and seq=4",
            "1 row updated",
        ),
    ] {
        assert_eq!(run_sql_with(sql, &mut store), expected);
    }
    assert!(run_sql_with(count, &mut store).ends_with("\n4\n"));
    store.rollback().unwrap();
    assert!(run_sql_with(count, &mut store).ends_with("\n0\n"));

    let rows = &mut store.db.table_mut("lines").unwrap().rows;
    rows[0][0] = Value::Int(1 + rows.len() as i64);
    assert!(Grid::build(rows, 0, 1).is_none(), "span exceeds row count");
    for invalid in [Value::Null, Value::Float(0.5), Value::Int(i64::MAX)] {
        rows[0][0] = invalid;
        assert!(Grid::build(rows, 0, 1).is_none());
    }
}
