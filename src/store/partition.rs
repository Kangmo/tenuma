//! A scoped partition has exclusive access to its tables. The batch binder
//! allows only reads, append and replacement. Preserve displaced rows to
//! undo a failed batch without eagerly cloning entire tables.
use super::{Store, Table, Value};
use std::sync::Arc;

// Swap in the new data and keep the displaced value in the same slot.
// A batch can touch one cell, then replace its row, then edit it again.
// Replaying the same swaps in reverse restores all three versions.
pub(crate) enum Replacement {
    Row(usize, Vec<Value>),
    Cell {
        row: usize,
        column: usize,
        value: Value,
    },
}

impl Replacement {
    pub(super) fn swap(&mut self, table: &mut Table) {
        match self {
            Self::Row(row, values) => std::mem::swap(&mut table.rows[*row], values),
            Self::Cell { row, column, value } => {
                std::mem::swap(&mut table.rows[*row][*column], value);
            }
        }
    }
}

pub(super) struct Undo {
    original_len: usize,
    pub(super) replaced: Vec<Replacement>,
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
                    for mut previous in changes.replaced.into_iter().rev() {
                        previous.swap(table);
                    }
                    table.rows.truncate(changes.original_len);
                }
            }
            *slot = table;
        }
    }
}
