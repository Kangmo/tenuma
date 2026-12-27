//! Process-wide admission for the local primary. No waiting for worker
//! capacity while a session holds a transaction snapshot.
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone)]
pub(super) struct Capacity(Arc<AtomicUsize>);

#[must_use]
pub(super) struct Reservation {
    pool: Capacity,
    count: usize,
}

impl Capacity {
    fn new(limit: usize) -> Self {
        Self(Arc::new(AtomicUsize::new(limit)))
    }

    pub fn reserve(&self, count: usize) -> Option<Reservation> {
        // Only the number of available slots is shared. The counter does
        // not publish any session data to the next holder.
        self.0
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |free| {
                free.checked_sub(count)
            })
            .ok()?;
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

pub(super) struct Limits {
    pub sessions: Capacity,
    pub batch_threads: Capacity,
    pub timeout: Duration,
}

impl Limits {
    pub fn load() -> io::Result<Self> {
        let sessions = setting("ORACLE_MAX_SESSIONS", 64, 1)?;
        let threads = setting("ORACLE_BATCH_THREADS", 63, 0)?;
        let timeout = setting("ORACLE_IO_TIMEOUT_SECS", 300, 1)?;
        Ok(Self {
            sessions: Capacity::new(sessions as usize),
            batch_threads: Capacity::new(threads as usize),
            timeout: Duration::from_secs(timeout.into()),
        })
    }
}

fn setting(name: &str, default: u32, minimum: u32) -> io::Result<u32> {
    let Some(value) = std::env::var_os(name) else {
        return Ok(default);
    };
    value
        .to_str()
        .and_then(|text| text.parse().ok())
        .filter(|&n| n >= minimum)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{name} must be an unsigned 32-bit integer of at least {minimum}"),
            )
        })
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
