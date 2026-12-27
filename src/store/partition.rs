//! A scoped partition has exclusive access to its tables. The batch binder
//! allows only reads, append and replacement. Preserve displaced rows to
//! undo a failed batch without eagerly cloning entire tables.
use super::{Store, Table, Value};
use std::sync::Arc;

pub(super) struct Undo {
    original_len: usize,
    pub(super) replaced: Vec<(usize, Vec<Value>)>,
}

#[derive(Default)]
pub(crate) struct Partition<'a> {
    pub store: Store,
    destinations: Vec<&'a mut Arc<Table>>,
    pub publish: bool,
}

impl<'a> Partition<'a> {
    pub fn take(&mut self, slot: &'a mut Arc<Table>) {
        let undo = Undo {
            original_len: slot.rows.len(),
            replaced: Vec::new(),
        };
        self.store.undo.insert(slot.name.clone(), undo);
        self.store.db.tables.push(std::mem::take(slot));
        self.destinations.push(slot);
    }
}

impl Drop for Partition<'_> {
    fn drop(&mut self) {
        for (slot, mut table) in self
            .destinations
            .drain(..)
            .zip(self.store.db.tables.drain(..))
        {
            if !self.publish {
                let changes = self.store.undo.remove(&table.name).unwrap();
                if !changes.replaced.is_empty() || table.rows.len() != changes.original_len {
                    let table = Arc::make_mut(&mut table);
                    for (position, previous) in changes.replaced.into_iter().rev() {
                        table.rows[position] = previous;
                    }
                    table.rows.truncate(changes.original_len);
                }
            }
            *slot = table;
        }
    }
}
