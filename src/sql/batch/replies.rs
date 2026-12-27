//! One append-only UTF-8 buffer per worker. A reply becomes readable only
//! after the worker records its end and the entire batch succeeds.
use crate::capacity::Capacity;
use crate::mlir::{ReplyText, REPLY_TOO_LARGE};

/// Caller-owned storage for Batch::execute_into. Retains capacity until
/// dropped or trimmed. No references into a table survive execution.
#[derive(Default)]
pub struct ReplyBuffers {
    pub(super) lanes: Vec<Lane>,
}

impl ReplyBuffers {
    /// Limit idle session memory, including inactive workers and offsets.
    pub(crate) fn trim(&mut self) {
        const IDLE_BYTES: usize = 1024 * 1024;
        let retained = self.lanes.capacity() * size_of::<Lane>()
            + self
                .lanes
                .iter()
                .map(|lane| lane.text.capacity() + lane.ends.capacity() * size_of::<usize>())
                .sum::<usize>();
        if retained > IDLE_BYTES {
            *self = Self::default();
        }
    }
}

#[derive(Default)]
pub(super) struct Lane {
    pub(super) text: ReplyText,
    ends: Vec<usize>,
}

impl Lane {
    pub(super) fn reset(&mut self, count: usize, limit: Option<usize>) -> Result<(), String> {
        self.ends.clear();
        self.ends.try_reserve(count).map_err(|_| REPLY_TOO_LARGE)?;
        // The mixed prepared trace averages about 39 bytes per reply.
        const TYPICAL_BYTES: usize = 40;
        self.text
            .reset(limit, count.saturating_mul(TYPICAL_BYTES))
            .map_err(|_| REPLY_TOO_LARGE.to_owned())
    }

    pub(super) fn record(&mut self, budget: Option<&Capacity>) -> Result<(), String> {
        let end = self.text.as_str().len();
        let start = self.ends.last().copied().unwrap_or(0);
        if budget.is_some_and(|bytes| !bytes.consume(end - start)) {
            return Err(REPLY_TOO_LARGE.into());
        }
        self.ends.push(end);
        Ok(())
    }

    pub(super) fn get(&self, ordinal: usize) -> &str {
        let start = if ordinal == 0 {
            0
        } else {
            self.ends[ordinal - 1]
        };
        &self.text.as_str()[start..self.ends[ordinal]]
    }
}

#[test]
fn trim_counts_inactive_metadata_and_payload() {
    let mut pool = ReplyBuffers::default();
    pool.lanes.resize_with(2, Lane::default);
    pool.lanes[0].reset(10, None).unwrap();
    pool.trim();
    assert_eq!(pool.lanes.len(), 2);
    pool.lanes[1].reset(150_000, Some(1)).unwrap();
    pool.trim();
    assert!(pool.lanes.is_empty());
    pool.lanes.push(Lane::default());
    pool.lanes[0].reset(25_000, None).unwrap();
    pool.trim();
    assert!(pool.lanes.is_empty());
}
