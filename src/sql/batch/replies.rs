//! One append-only UTF-8 buffer per worker. A reply becomes readable only
//! after the worker records its range and the entire batch succeeds.
use crate::capacity::Capacity;
use crate::mlir::{ReplyText, REPLY_TOO_LARGE};
use std::ops::Range;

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
                .map(|lane| {
                    lane.text.capacity() + lane.ranges.capacity() * size_of::<Range<usize>>()
                })
                .sum::<usize>();
        if retained > IDLE_BYTES {
            *self = Self::default();
        }
    }
}

#[derive(Default)]
pub(super) struct Lane {
    pub(super) text: ReplyText,
    ranges: Vec<Range<usize>>,
}

impl Lane {
    pub(super) fn reset(&mut self, count: usize, limit: Option<usize>) -> Result<(), String> {
        self.ranges.clear();
        self.ranges
            .try_reserve(count)
            .map_err(|_| REPLY_TOO_LARGE)?;
        // The mixed prepared trace averages about 39 bytes per reply.
        const TYPICAL_BYTES: usize = 40;
        self.text
            .reset(limit, count.saturating_mul(TYPICAL_BYTES))
            .map_err(|_| REPLY_TOO_LARGE.to_owned())
    }

    pub(super) fn record(&mut self, budget: Option<&Capacity>) -> Result<(), String> {
        let range = self.text.take_range();
        if budget.is_some_and(|bytes| !bytes.consume(range.len())) {
            return Err(REPLY_TOO_LARGE.into());
        }
        self.ranges.push(range);
        Ok(())
    }

    pub(super) fn get(&self, ordinal: usize) -> &str {
        &self.text.as_str()[self.ranges[ordinal].clone()]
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
