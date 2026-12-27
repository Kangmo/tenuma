//! Process-wide admission for the local primary. No waiting for worker
//! capacity while a session holds a transaction snapshot.
use crate::capacity::Capacity;
use std::io;
use std::time::Duration;

pub(super) struct Limits {
    pub sessions: Capacity,
    pub batch_threads: Capacity,
    pub timeout: Duration,
    pub reply_bytes: usize,
    pub shared_bytes: usize,
}

impl Limits {
    pub fn load() -> io::Result<Self> {
        let sessions = setting("ORACLE_MAX_SESSIONS", 64, 1)?;
        let threads = setting("ORACLE_BATCH_THREADS", 63, 0)?;
        let timeout = setting("ORACLE_IO_TIMEOUT_SECS", 300, 1)?;
        let reply_bytes = setting("ORACLE_MAX_REPLY_BYTES", 64 * 1024 * 1024, 1)?;
        let shared_bytes = setting("ORACLE_SHARED_REPLY_BYTES", 0, 0)? as usize;
        if shared_bytes != 0 {
            super::shared::validate_size(shared_bytes)?;
        }
        Ok(Self {
            shared_bytes,
            reply_bytes: reply_bytes as usize,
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
