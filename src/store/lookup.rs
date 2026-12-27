//! Lazy, in-memory access paths. The weak handle is a version token:
//! Arc::make_mut invalidates it even when there are no live readers.
use super::{Db, Store};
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
    pub(super) fn version(&self, name: &str) -> Option<&Arc<Table>> {
        let name = self.resolve_name(name);
        self.tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(name))
    }
}

impl Store {
    pub(crate) fn candidates(
        &mut self,
        name: &str,
        condition: Option<&Expr>,
    ) -> Option<Vec<usize>> {
        let (column, key) = equality(condition?)??;
        let table = self.db.version(name)?;
        let bare = column.rsplit('.').next()?;
        let column = table
            .cols
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(bare))?;
        let index = Self::lookup_index(&mut self.lookups, table, column)?;
        Some(index.buckets.get(&key).cloned().unwrap_or_default())
    }

    fn lookup_index<'a>(
        lookups: &'a mut Lookups,
        table: &Arc<Table>,
        column: usize,
    ) -> Option<&'a mut Index> {
        if table.rows.len() < MIN_ROWS {
            return None;
        }
        let version = Arc::downgrade(table);
        let indexes = &mut lookups.0;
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
        let index = Self::lookup_index(&mut self.lookups, table, filter.group)?;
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

    pub(crate) fn replace_rows(&mut self, name: &str, changes: HashMap<usize, Vec<Value>>) {
        let table = self.db.version(name).unwrap();
        let old = Arc::downgrade(table);
        // Key changes discard the affected index. Other indexes can follow
        // the new version since neither row order nor their keys changed.
        self.lookups.0.retain(|index| {
            !index.version.ptr_eq(&old)
                || changes.iter().all(|(&pos, row)| {
                    let before = &table.rows[pos][index.column];
                    let after = &row[index.column];
                    (before.is_null() && after.is_null())
                        || (before.numeric_key().is_some()
                            && before.numeric_key() == after.numeric_key())
                })
        });
        let target = self.db.table_mut(name).unwrap();
        let mut undo = self.undo.get_mut(&target.name);
        for (pos, row) in changes {
            let previous = std::mem::replace(&mut target.rows[pos], row);
            if let Some(log) = &mut undo {
                log.replaced.push((pos, previous));
            }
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
        let lookup = |store: &mut Store| store.candidates("SAMPLE", Some(&condition));
        assert_eq!(lookup(&mut store), Some(vec![17]));
        let bucket = |store: &Store| store.lookups.0[0].buckets[&17f64.to_bits()].as_ptr();
        let original = bucket(&store);
        run_sql_with("update sample set v=10 where id=17", &mut store);
        assert_eq!(lookup(&mut store), Some(vec![17]));
        assert_eq!(bucket(&store), original);
        run_sql_with("insert into sample values(17,19)", &mut store);
        assert_eq!(lookup(&mut store), Some(vec![17, MIN_ROWS]));
        run_sql_with("update sample set id=99 where id=17", &mut store);
        assert!(store.lookups.0.is_empty());
        assert_eq!(lookup(&mut store), Some(vec![]));
        run_sql_with("insert into sample values('mixed',0)", &mut store);
        assert_eq!(lookup(&mut store), None);
    }
}
