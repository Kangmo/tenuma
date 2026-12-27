//! Lazy, in-memory access paths. The weak handle is a version token:
//! Arc::make_mut invalidates it even when there are no live readers.
use super::{positions, Db, Hits, Positions, Replacement, Store, Undo};
use crate::sql::ast::{Expr, Table, Value};
mod buckets;
mod grid;
use crate::sql::RowCtx;
use grid::Grid;
#[cfg(test)]
mod versions;
use buckets::Buckets;
use std::sync::{Arc, Weak};

#[cfg(test)]
thread_local! {
    static INDEX_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static PROBE_TOKENS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

const MIN_ROWS: usize = 64;
// Repeated two-column filters pay for the extra native comparisons even
// on short scans. At eight rows the measured four-statement batches
// benefited on both CPU placements. Keep single-key proofs unchanged.
const MIN_PAIR_ROWS: usize = 8;
const MAX_INDEXES: usize = 8;

#[derive(Default)]
pub(crate) struct Lookups {
    indexes: Vec<Index>,
    // Strict batch workers own one table group at a time. All changes
    // pass through replace_rows or append_rows before its next probe.
    single_table: bool,
}

struct Packed {
    key: u64,
    measure: usize,
    values: Vec<f64>,
}

struct Index {
    grid: Option<Grid>,
    packed: Option<Packed>,
    version: Weak<Table>,
    column: usize,
    buckets: Buckets,
    ordered: Vec<OrderedGroup>,
}

// The buckets of one index are disjoint and nonempty buckets have
// distinct first positions. Their identities last only until a rebuild.
#[derive(PartialEq)]
struct OrderedGroup {
    first_row: usize,
    column: usize,
    ascending: bool,
}

pub(crate) struct ProbeGroup<'a> {
    positions: Hits<'a>,
    ordered: &'a mut Vec<OrderedGroup>,
}

impl<'a> ProbeGroup<'a> {
    pub(crate) fn into_positions(self) -> Hits<'a> {
        self.positions
    }

    // Memoize positive proofs only for long runs. Bound linear search and
    // metadata to 32 entries (768 bytes per index on x86-64).
    pub(crate) fn ordered_by(
        &mut self,
        column: usize,
        ascending: bool,
        verify: impl FnOnce(Positions<'_>) -> bool,
    ) -> bool {
        const MAX_PROOFS: usize = 32;
        let candidates = positions(0, Some(self.positions));
        if candidates.len() < MIN_ROWS {
            return verify(candidates);
        }
        let proof = OrderedGroup {
            first_row: candidates.clone().next().unwrap(),
            column,
            ascending,
        };
        if self.ordered.contains(&proof) {
            return true;
        }
        let valid = verify(candidates);
        if valid && self.ordered.len() < MAX_PROOFS {
            self.ordered.push(proof);
        }
        valid
    }
}

impl Index {
    fn preserves_key(&self, table: &Table, change: &Replacement) -> bool {
        let same = |column: usize| {
            let (position, after) = match change {
                Replacement::Row(row, values) => (*row, values.get(column)),
                Replacement::Cell {
                    row,
                    column: slot,
                    value,
                } if *slot == column => (*row, Some(value)),
                Replacement::Cell { .. } => return true,
            };
            let (Some(before), Some(after)) = (table.rows[position].get(column), after) else {
                return false;
            };
            (before.is_null() && after.is_null())
                || (before.numeric_key().is_some() && before.numeric_key() == after.numeric_key())
        };
        same(self.column) && self.grid.as_ref().is_none_or(|grid| same(grid.column))
    }

    fn append(&mut self, table: &Table, start: usize) -> Option<()> {
        self.ordered.clear();
        // Appended coordinates may exceed either bound. Promote once to
        // primary buckets and let the native residual check both columns.
        if self.grid.take().is_some() {
            self.buckets = Buckets::hashed(&table.rows, self.column)?;
            Some(())
        } else {
            self.buckets.append(&table.rows, start, self.column)
        }
    }

    fn group(&mut self, probe: &Probe) -> ProbeGroup<'_> {
        let hits = if let Some(grid) = &self.grid {
            probe
                .second
                .and_then(|other| grid.offset(probe.first.key, other.key))
                .and_then(|slot| self.buckets.get_offset(slot))
        } else {
            self.buckets.get(probe.first.key).map(Hits::Slice)
        };
        ProbeGroup {
            positions: hits.unwrap_or(Hits::Slice(&[])),
            ordered: &mut self.ordered,
        }
    }
}

#[derive(Clone, Copy)]
struct Equality {
    column: usize,
    key: u64,
}

// Bind at most two distinct columns, but validate the whole conjunction.
// Only a pure predicate may skip rows. Every hit still runs the residual.
fn equalities(expr: &Expr, schema: &RowCtx, keys: &mut [Option<Equality>; 2]) -> Option<()> {
    match expr {
        Expr::Bin { op, left, right } if op == "and" => {
            equalities(left, schema, keys)?;
            equalities(right, schema, keys)
        }
        Expr::Bin { op, left, right }
            if matches!(op.as_str(), "=" | "<>" | "<" | ">" | "<=" | ">=") =>
        {
            let (name, value) = match (&**left, &**right) {
                (Expr::Col(name), Expr::Lit(value)) | (Expr::Lit(value), Expr::Col(name)) => {
                    (name, value)
                }
                _ => return None,
            };
            if name.eq_ignore_ascii_case("ROWNUM") {
                return None;
            }
            let key = value.numeric_key()?;
            if op == "=" && keys[1].is_none() {
                let column = schema.slot(name)?;
                let term = Equality { column, key };
                match keys[0] {
                    None => keys[0] = Some(term),
                    Some(first) if first.column != column => keys[1] = Some(term),
                    _ => {}
                }
            }
            Some(())
        }
        Expr::IsNull { expr, .. } if matches!(&**expr, Expr::Col(_)) => Some(()),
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
    first: Equality,
    second: Option<Equality>,
}

impl Probe {
    pub(crate) fn bind(table: &Table, condition: &Expr) -> Option<Self> {
        let mut keys = [None; 2];
        equalities(condition, &RowCtx::new(&table.cols, &[], &[]), &mut keys)?;
        Some(Self {
            first: keys[0]?,
            second: keys[1],
        })
    }
}

impl Lookups {
    /// A batch worker visits all statements for one table consecutively.
    /// Reuse the directory, but release the finished group's index data.
    pub(crate) fn start_group(&mut self, single_table: bool) {
        self.indexes.clear();
        self.single_table = single_table;
    }

    pub(crate) fn release_group(&mut self) {
        if self.single_table {
            self.start_group(false);
        }
    }

    // Release our own weak tokens before Arc::make_mut. Otherwise even
    // an exclusive write moves the table into a new allocation. External
    // readers and tokens must still trigger normal copy-on-write behavior.
    fn detach(&mut self, table: &Arc<Table>, changes: &[Replacement]) -> bool {
        let mut detached = false;
        self.indexes.retain_mut(|index| {
            if !self.single_table && index.version.as_ptr() != Arc::as_ptr(table) {
                // Also discard any empty token left by an interrupted edit.
                return index.version.strong_count() != 0;
            }
            if !changes
                .iter()
                .all(|change| index.preserves_key(table, change))
            {
                return false;
            }
            // Unrelated payload changes still require a fresh residual,
            // but cannot change the ordering of an existing bucket.
            index.ordered.retain(|proof| {
                changes.iter().all(|change| {
                    matches!(change, Replacement::Cell { column, .. } if *column != proof.column)
                })
            });
            index.packed = None;
            if !self.single_table {
                index.version = Weak::new();
                detached = true;
            }
            true
        });
        detached
    }

    // No other lookup can run between detach and refresh. Only indexes
    // for this edit have empty tokens. Never adopt another version's keys.
    fn refresh(&mut self, table: &Arc<Table>, appended_from: Option<usize>) {
        self.indexes.retain_mut(|index| {
            if !index.version.ptr_eq(&Weak::new()) {
                return true;
            }
            if !self.single_table {
                index.version = Arc::downgrade(table);
            }
            appended_from.is_none_or(|start| index.append(table, start).is_some())
        });
    }

    /// None requires a scan. An empty group is a proven index miss.
    /// A borrow prevents eviction or mutation until the last position is read.
    pub(crate) fn probe(&mut self, table: &Arc<Table>, probe: Option<&Probe>) -> Option<Hits<'_>> {
        self.probe_group(table, probe)
            .map(ProbeGroup::into_positions)
    }

    pub(crate) fn probe_group(
        &mut self,
        table: &Arc<Table>,
        probe: Option<&Probe>,
    ) -> Option<ProbeGroup<'_>> {
        let probe = probe?;
        let second = probe.second.map(|term| term.column);
        let index = self.lookup_index(table, probe.first.column, second)?;
        Some(index.group(probe))
    }

    fn lookup_index(
        &mut self,
        table: &Arc<Table>,
        column: usize,
        second: Option<usize>,
    ) -> Option<&mut Index> {
        let minimum = if second.is_some() {
            MIN_PAIR_ROWS
        } else {
            MIN_ROWS
        };
        if table.rows.len() < minimum {
            return None;
        }
        // The live Arc pins its address. A retained Weak also prevents
        // address reuse after a version expires. Comparing the two pointers
        // needs no temporary reference-count update on a hit.
        let version = Arc::as_ptr(table);
        let indexes = &mut self.indexes;
        // A sole token for the borrowed table is necessarily live. Keep
        // eager cleanup for mixed caches and for a change of version.
        if !self.single_table
            && (indexes.len() > 1
                || indexes
                    .first()
                    .is_some_and(|i| i.version.as_ptr() != version))
        {
            indexes.retain(|index| index.version.strong_count() != 0);
        }
        let position = indexes.iter().position(|i| {
            (self.single_table || i.version.as_ptr() == version)
                && i.column == column
                && i.grid
                    .as_ref()
                    .is_none_or(|grid| Some(grid.column) == second)
        });
        if let Some(pos) = position {
            Some(&mut indexes[pos])
        } else {
            let (grid, buckets) =
                match second.and_then(|other| Grid::build(&table.rows, column, other)) {
                    Some((grid, buckets)) => (Some(grid), buckets),
                    None => (None, Buckets::build(&table.rows, column)?),
                };
            #[cfg(test)]
            INDEX_BUILDS.set(INDEX_BUILDS.get() + 1);
            let version = if self.single_table {
                Weak::new()
            } else {
                #[cfg(test)]
                PROBE_TOKENS.set(PROBE_TOKENS.get() + 1);
                Arc::downgrade(table)
            };
            let new = Index {
                grid,
                version,
                packed: None,
                ordered: Vec::new(),
                column,
                buckets,
            };
            if indexes.len() == MAX_INDEXES {
                indexes.remove(0);
            }
            indexes.push(new);
            indexes.last_mut()
        }
    }
}

impl Lookups {
    /// Each row contributes at most one finite numeric key. Equality of
    /// these counts therefore proves that every row has a distinct value.
    /// Rounding collisions, NULLs and unsupported values refuse the proof.
    pub(crate) fn distinct_numeric_column(&mut self, table: &Arc<Table>, column: usize) -> bool {
        self.lookup_index(table, column, None)
            .is_some_and(|index| index.buckets.len() == table.rows.len())
    }
}

impl Store {
    #[cfg(test)]
    fn distinct_numeric_column(&mut self, name: &str, column: usize) -> bool {
        self.db
            .version(name)
            .is_some_and(|table| self.lookups.distinct_numeric_column(table, column))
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
        let index = self.lookups.lookup_index(table, filter.group, None)?;
        let key = filter.key;
        let measure = filter.measure;
        if !index
            .packed
            .as_ref()
            .is_some_and(|p| p.key == key && p.measure == measure)
        {
            let positions = index.buckets.get(key)?;
            if !(MIN_GROUP..=MAX_GROUP).contains(&positions.len()) {
                return None;
            }
            let mut values = Vec::with_capacity(positions.len());
            for &i in positions {
                values.push(f64::from_bits(table.rows[i].get(measure)?.narrow_key()?));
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
        if self.lookups.indexes.is_empty() {
            if let Some(table) = self.db.table_mut(name) {
                table.rows.extend(rows);
            }
            return;
        }
        let Some(table) = self.db.version(name) else {
            return;
        };
        let start = table.rows.len();
        let detached = self.lookups.detach(table, &[]);
        self.db.table_mut(name).unwrap().rows.extend(rows);
        if detached || self.lookups.single_table {
            self.lookups
                .refresh(self.db.version(name).unwrap(), Some(start));
        }
    }

    pub(crate) fn replace_rows(&mut self, slot: usize, undo: &mut Undo) {
        let version = &mut self.db.tables[slot];
        let changes = &mut undo.changes[undo.applied..];
        let detached = !self.lookups.indexes.is_empty() && self.lookups.detach(version, changes);
        let target = Arc::make_mut(version);
        for change in changes {
            change.swap(target);
            // Even an unwind can only roll back completed swaps.
            undo.applied += 1;
        }
        if detached {
            self.lookups.refresh(version, None);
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
                .indexes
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
            match store.lookups.probe(table, Some(probe))? {
                Hits::Slice(rows) => Some(rows),
                Hits::Run { .. } => panic!("single-column probe returned a pair run"),
            }
        }
        assert_eq!(lookup(&mut store, &probe), Some(&[17][..]));
        let bucket = |store: &mut Store| {
            store.lookups.indexes[0]
                .buckets
                .get(17f64.to_bits())
                .unwrap()
                .as_ptr()
        };
        let original = bucket(&mut store);
        let hits = lookup(&mut store, &probe).unwrap();
        assert_eq!(hits.as_ptr(), original, "copied index hits");
        run_sql_with("update sample set v=10 where id=17", &mut store);
        assert_eq!(lookup(&mut store, &probe), Some(&[17][..]));
        assert_eq!(bucket(&mut store), original);
        run_sql_with("insert into sample values(17,19)", &mut store);
        assert_eq!(lookup(&mut store, &probe), Some(&[17, MIN_ROWS][..]));
        run_sql_with("update sample set id=99 where id=17", &mut store);
        assert!(store.lookups.indexes.is_empty());
        assert_eq!(lookup(&mut store, &probe), Some(&[][..]));
        run_sql_with("insert into sample values('mixed',0)", &mut store);
        assert_eq!(lookup(&mut store, &probe), None);
    }
}

#[cfg(test)]
mod pairs;
