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

// One journal per partition-local table. The prefix holds before-images
// from completed swaps. The tail belongs to the statement being checked.
#[derive(Default)]
pub(crate) struct Undo {
    original_len: usize,
    pub(crate) changes: Vec<Replacement>,
    pub(super) applied: usize,
}

#[derive(Default)]
pub(crate) struct Partition<'a> {
    pub store: Store,
    pub undo: Vec<Undo>,
    destinations: Vec<&'a mut Arc<Table>>,
    pub publish: bool,
}

impl<'a> Partition<'a> {
    pub fn take(&mut self, slot: &'a mut Arc<Table>, point_cells: usize) {
        // Estimate one hit per UPDATE. Bound speculative space for misses.
        // Range statements can still grow past the initial reservation.
        const MAX_INITIAL_BYTES: usize = 1024 * 1024;
        let capacity = point_cells.min(MAX_INITIAL_BYTES / size_of::<Replacement>());
        self.undo.push(Undo {
            original_len: slot.rows.len(),
            changes: Vec::with_capacity(capacity),
            applied: 0,
        });
        self.store.db.tables.push(std::mem::take(slot));
        self.destinations.push(slot);
    }
}

impl Drop for Partition<'_> {
    fn drop(&mut self) {
        for ((slot, mut table), mut undo) in self
            .destinations
            .drain(..)
            .zip(self.store.db.tables.drain(..))
            .zip(self.undo.drain(..))
        {
            if !self.publish && (undo.applied != 0 || table.rows.len() != undo.original_len) {
                let table = Arc::make_mut(&mut table);
                for previous in undo.changes[..undo.applied].iter_mut().rev() {
                    previous.swap(table);
                }
                table.rows.truncate(undo.original_len);
            }
            *slot = table;
        }
    }
}
