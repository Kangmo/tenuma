//! Lazy, in-memory access paths. The weak handle is a version token:
//! Arc::make_mut invalidates it even when there are no live readers.
use super::{Db, Replacement, Store};
use crate::sql::ast::{Expr, Table, Value};
use std::collections::HashMap;
use std::sync::{Arc, Weak};

const MIN_ROWS: usize = 64;
const MAX_INDEXES: usize = 8;

#[derive(Default)]
pub(crate) struct Lookups(Vec<Index>);

struct Packed {
    key: u64,
    measure: usize,
    values: Vec<f64>,
}

struct Index {
    packed: Option<Packed>,
    version: Weak<Table>,
    column: usize,
    buckets: HashMap<u64, Vec<usize>>,
}

impl Index {
    fn preserves_key(&self, table: &Table, change: &Replacement) -> bool {
        let (position, after) = match change {
            Replacement::Row(row, values) => (*row, &values[self.column]),
            Replacement::Cell { row, column, value } if *column == self.column => (*row, value),
            Replacement::Cell { .. } => return true,
        };
        let before = &table.rows[position][self.column];
        (before.is_null() && after.is_null())
            || (before.numeric_key().is_some() && before.numeric_key() == after.numeric_key())
    }

    fn extend(&mut self, rows: &[Vec<Value>], start: usize) -> Option<()> {
        for (offset, row) in rows.iter().enumerate() {
            let value = row.get(self.column)?;
            if !value.is_null() {
                self.buckets
                    .entry(value.numeric_key()?)
                    .or_default()
                    .push(start + offset);
            }
        }
        Some(())
    }
}

// Only skip evaluations of pure conjunctions. ROWNUM and sequence calls
// must not change meaning. The full residual predicate checks every hit.
fn equality(expr: &Expr) -> Option<Option<(&str, u64)>> {
    match expr {
        Expr::Bin { op, left, right } if op == "and" => Some(equality(left)?.or(equality(right)?)),
        Expr::Bin { op, left, right }
            if matches!(op.as_str(), "=" | "<>" | "<" | ">" | "<=" | ">=") =>
        {
            let (column, value) = match (&**left, &**right) {
                (Expr::Col(name), Expr::Lit(value)) | (Expr::Lit(value), Expr::Col(name)) => {
                    (name, value)
                }
                _ => return None,
            };
            if column.eq_ignore_ascii_case("ROWNUM") {
                return None;
            }
            let key = value.numeric_key()?;
            Some((op == "=").then_some((column.as_str(), key)))
        }
        Expr::IsNull { expr, .. } if matches!(&**expr, Expr::Col(_)) => Some(None),
        _ => None,
    }
}

impl Db {
    pub(crate) fn version(&self, name: &str) -> Option<&Arc<Table>> {
        let name = self.resolve_name(name);
        self.tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(name))
    }
}

/// Bound against the schema only. The current version is resolved at execution.
pub(crate) struct Probe {
    column: usize,
    key: u64,
}

impl Probe {
    pub(crate) fn bind(table: &Table, condition: &Expr) -> Option<Self> {
        let (column, key) = equality(condition)??;
        let bare = column.rsplit('.').next()?;
        let column = table
            .cols
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(bare))?;
        Some(Self { column, key })
    }
}

impl Lookups {
    /// None requires a scan. An empty slice is a proven index miss.
    /// A borrow prevents eviction or mutation until the last position is read.
    pub(crate) fn probe(&mut self, table: &Arc<Table>, probe: Option<&Probe>) -> Option<&[usize]> {
        let Probe { column, key } = probe?;
        let index = self.lookup_index(table, *column)?;
        Some(index.buckets.get(key).map_or(&[], Vec::as_slice))
    }

    fn lookup_index(&mut self, table: &Arc<Table>, column: usize) -> Option<&mut Index> {
        if table.rows.len() < MIN_ROWS {
            return None;
        }
        let version = Arc::downgrade(table);
        let indexes = &mut self.0;
        indexes.retain(|index| index.version.strong_count() != 0);
        let position = indexes
            .iter()
            .position(|i| i.version.ptr_eq(&version) && i.column == column);
        if let Some(pos) = position {
            Some(&mut indexes[pos])
        } else {
            let mut new = Index {
                version,
                packed: None,
                column,
                buckets: HashMap::new(),
            };
            new.extend(&table.rows, 0)?;
            if indexes.len() == MAX_INDEXES {
                indexes.remove(0);
            }
            indexes.push(new);
            indexes.last_mut()
        }
    }
}

impl Store {
    /// Each row contributes at most one finite numeric key. Equality of
    /// these counts therefore proves that every row has a distinct value.
    /// Rounding collisions, NULLs and unsupported values refuse the proof.
    pub(crate) fn distinct_numeric_column(&mut self, name: &str, column: usize) -> bool {
        let Some(table) = self.db.version(name) else {
            return false;
        };
        self.lookups
            .lookup_index(table, column)
            .is_some_and(|index| index.buckets.len() == table.rows.len())
    }

    pub(crate) fn packed_values(
        &mut self,
        name: &str,
        filter: &crate::codegen::packed::Filter,
    ) -> Option<&[f64]> {
        // Keep one contiguous projection per index. Smaller buckets already
        // have cheap point probes. Bound extra storage to 1 MiB per index.
        const MIN_GROUP: usize = 32;
        const MAX_GROUP: usize = (1024 * 1024) / size_of::<f64>();
        let table = self.db.version(name)?;
        let index = self.lookups.lookup_index(table, filter.group)?;
        let key = filter.key;
        let measure = filter.measure;
        if !index
            .packed
            .as_ref()
            .is_some_and(|p| p.key == key && p.measure == measure)
        {
            let positions = index.buckets.get(&key)?;
            if !(MIN_GROUP..=MAX_GROUP).contains(&positions.len()) {
                return None;
            }
            let mut values = Vec::with_capacity(positions.len());
            for &i in positions {
                values.push(f64::from_bits(table.rows[i].get(measure)?.numeric_key()?));
            }
            index.packed = Some(Packed {
                key,
                measure,
                values,
            });
        }
        Some(&index.packed.as_ref()?.values)
    }

    pub(crate) fn append_rows(&mut self, name: &str, rows: Vec<Vec<Value>>) {
        if self.lookups.0.is_empty() {
            if let Some(table) = self.db.table_mut(name) {
                table.rows.extend(rows);
            }
            return;
        }
        let Some(table) = self.db.version(name) else {
            return;
        };
        let old = Arc::downgrade(table);
        let start = table.rows.len();
        self.db.table_mut(name).unwrap().rows.extend(rows);
        let next = self.db.version(name).unwrap();
        self.lookups.0.retain_mut(|index| {
            if !index.version.ptr_eq(&old) {
                return true;
            }
            index.packed = None;
            index.version = Arc::downgrade(next);
            index.extend(&next.rows[start..], start).is_some()
        });
    }

    pub(crate) fn replace_rows(&mut self, name: &str, changes: &mut Vec<Replacement>) {
        let table = self.db.version(name).unwrap();
        let old = Arc::downgrade(table);
        // Keep an index only if every replacement preserves its key.
        self.lookups.0.retain(|index| {
            !index.version.ptr_eq(&old)
                || changes
                    .iter()
                    .all(|change| index.preserves_key(table, change))
        });
        let target = self.db.table_mut(name).unwrap();
        let mut undo = self.undo.get_mut(&target.name);
        if let Some(log) = &mut undo {
            log.replaced.reserve(changes.len());
        }
        for change in changes.iter_mut() {
            change.swap(target);
        }
        if let Some(log) = undo {
            log.replaced.append(changes);
        } else {
            changes.clear();
        }
        let next = self.db.version(name).unwrap();
        for index in &mut self.lookups.0 {
            if index.version.ptr_eq(&old) {
                index.packed = None;
                index.version = Arc::downgrade(next);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::run_sql_with;

    #[test]
    fn numeric_proof_rejects_incomplete_and_colliding_columns() {
        let mut store = Store::memory();
        assert!(!store.distinct_numeric_column("T", 0));
        run_sql_with("create table t (id int)", &mut store);
        assert!(!store.distinct_numeric_column("T", 0));
        store.db.table_mut("T").unwrap().rows =
            (0..MIN_ROWS).map(|i| vec![Value::Int(i as i64)]).collect();
        assert!(store.distinct_numeric_column("T", 0));
        assert!(!store.distinct_numeric_column("T", 1));
        for value in [
            Value::Null,
            Value::Float(-0.0),
            Value::Float(f64::NAN),
            Value::Float(f64::INFINITY),
            Value::Text("other".into()),
            Value::Int(0),
        ] {
            store.db.table_mut("T").unwrap().rows[1][0] = value;
            assert!(!store.distinct_numeric_column("T", 0));
        }
        let rows = &mut store.db.table_mut("T").unwrap().rows;
        rows[0][0] = Value::Int(1 << 53);
        rows[1][0] = Value::Int((1 << 53) + 1);
        assert!(!store.distinct_numeric_column("T", 0));
    }

    #[test]
    fn payload_update_proves_keys_on_the_current_snapshot() {
        let mut store = Store::memory();
        run_sql_with(
            "create table t (id int primary key, v int check(v>=0))",
            &mut store,
        );
        let rows = (0..MIN_ROWS)
            .map(|i| format!("({i},0)"))
            .collect::<Vec<_>>()
            .join(",");
        run_sql_with(&format!("insert into t values {rows}"), &mut store);
        let update = "update t set v=v+1 where v>=0";
        assert_eq!(
            run_sql_with(update, &mut store),
            format!("{MIN_ROWS} rows updated")
        );
        assert!(
            store
                .lookups
                .0
                .iter()
                .any(|index| { index.column == 0 && index.buckets.len() == MIN_ROWS }),
            "missing resident key proof"
        );

        for (sql, error) in [
            ("update t set id=2 where id=1", "ORA-00001"),
            ("update t set id=null", "ORA-01400"),
            ("update t set v=-1", "ORA-02290"),
        ] {
            assert!(run_sql_with(sql, &mut store).starts_with(error), "{sql}");
        }
        // Simulate a duplicate imported from an earlier snapshot. It must
        // invalidate the previous proof even if no key is being assigned.
        store.begin();
        store.db.table_mut("T").unwrap().rows[1][0] = Value::Int(0);
        assert!(run_sql_with(update, &mut store).starts_with("ORA-00001"));
        store.rollback().unwrap();
        assert_eq!(
            run_sql_with(update, &mut store),
            format!("{MIN_ROWS} rows updated")
        );
    }

    #[test]
    fn probe_reuses_positions_for_payload_updates_and_appends() {
        let mut store = Store::memory();
        run_sql_with("create table sample (id int,v int)", &mut store);
        let rows = (0..MIN_ROWS)
            .map(|i| format!("({i},0)"))
            .collect::<Vec<_>>()
            .join(",");
        run_sql_with(&format!("insert into sample values {rows}"), &mut store);
        let condition = Expr::Bin {
            op: "=".into(),
            left: Box::new(Expr::Col("ID".into())),
            right: Box::new(Expr::Lit(Value::Float(17.0))),
        };
        let probe = Probe::bind(store.db.table("SAMPLE").unwrap(), &condition).unwrap();
        fn lookup<'a>(store: &'a mut Store, probe: &Probe) -> Option<&'a [usize]> {
            let table = store.db.version("SAMPLE").unwrap();
            store.lookups.probe(table, Some(probe))
        }
        assert_eq!(lookup(&mut store, &probe), Some(&[17][..]));
        let bucket = |store: &Store| store.lookups.0[0].buckets[&17f64.to_bits()].as_ptr();
        let original = bucket(&store);
        let hits = lookup(&mut store, &probe).unwrap();
        assert_eq!(hits.as_ptr(), original, "copied index hits");
        run_sql_with("update sample set v=10 where id=17", &mut store);
        assert_eq!(lookup(&mut store, &probe), Some(&[17][..]));
        assert_eq!(bucket(&store), original);
        run_sql_with("insert into sample values(17,19)", &mut store);
        assert_eq!(lookup(&mut store, &probe), Some(&[17, MIN_ROWS][..]));
        run_sql_with("update sample set id=99 where id=17", &mut store);
        assert!(store.lookups.0.is_empty());
        assert_eq!(lookup(&mut store, &probe), Some(&[][..]));
        run_sql_with("insert into sample values('mixed',0)", &mut store);
        assert_eq!(lookup(&mut store, &probe), None);
    }
}
