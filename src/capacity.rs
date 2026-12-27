//! Shared capacity for concurrent session slots, workers and reply bytes.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct Capacity(Arc<AtomicUsize>);

#[must_use]
pub(crate) struct Reservation {
    pool: Capacity,
    count: usize,
}

impl Capacity {
    pub(crate) fn new(limit: usize) -> Self {
        Self(Arc::new(AtomicUsize::new(limit)))
    }

    pub(crate) fn consume(&self, count: usize) -> bool {
        // Only the remaining count is shared, never application data.
        self.0
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |free| {
                free.checked_sub(count)
            })
            .is_ok()
    }

    pub(crate) fn reserve(&self, count: usize) -> Option<Reservation> {
        if !self.consume(count) {
            return None;
        }
        Some(Reservation {
            pool: self.clone(),
            count,
        })
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.pool.0.fetch_add(self.count, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_reservations_are_all_or_nothing_and_reusable() {
        let pool = Capacity::new(3);
        let held = pool.reserve(2).unwrap();
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    assert!(pool.reserve(2).is_none());
                    let _last = pool.reserve(1).unwrap();
                    assert!(pool.reserve(1).is_none());
                    assert!(pool.reserve(0).is_some());
                })
                .join()
                .unwrap();
        });
        assert!(pool.reserve(2).is_none());
        drop(held);
        assert!(pool.reserve(3).is_some());
    }
}
