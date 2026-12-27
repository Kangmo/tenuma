//! A backup and a restore both create a fresh, self-contained HA directory.
//! Only committed generations are visible through the publication lock.
use super::{lock_file, Snapshot, Storage, POLL};
use std::ffi::CString;
use std::fs::{self, File, TryLockError};
use std::io;
use std::os::unix::{ffi::OsStrExt, fs::DirBuilderExt};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

fn read_committed(root: &Path) -> io::Result<Snapshot> {
    const LOCK_TIMEOUT: Duration = Duration::from_secs(15);
    let publication = File::open(root.join("publication.lock"))?;
    let deadline = Instant::now() + LOCK_TIMEOUT;
    loop {
        match publication.try_lock_shared() {
            Ok(()) => break,
            Err(TryLockError::Error(error)) => return Err(error),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::park_timeout(POLL);
            }
            Err(TryLockError::WouldBlock) => return Err(io::ErrorKind::TimedOut.into()),
        }
    }
    let mut snapshot = Snapshot::default();
    if !Storage::existing(root).refresh(&mut snapshot)? {
        return Err(io::Error::other("source has no committed HA generation"));
    }
    // File drop releases the shared lock before any destination writes.
    Ok(snapshot)
}

fn install(staging: &Path, destination: &Path) -> io::Result<()> {
    let from = CString::new(staging.as_os_str().as_bytes())?;
    let to = CString::new(destination.as_os_str().as_bytes())?;
    // SAFETY: both NUL-terminated paths are live for the entire syscall.
    // An existence check plus std::fs::rename could replace an empty
    // directory created by a competing process between those operations.
    let status = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if status != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Copy one validated committed generation. The new database starts its own
/// generation sequence at 1. Existing paths, even empty ones, are never replaced.
pub fn copy_snapshot(source: &Path, destination: &Path) -> io::Result<u64> {
    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    if destination.file_name().is_none()
        || parent.canonicalize()?.starts_with(source.canonicalize()?)
    {
        return Err(io::Error::other(
            "choose a new directory outside the source",
        ));
    }
    if destination.try_exists()? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let snapshot = read_committed(source)?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let staging = parent.join(format!(".oracle-stage-{}-{nonce}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&staging)?;
    let result = (|| {
        let storage = Storage::open(&staging)?;
        let guard = lock_file(&staging.join("publication.lock"))?;
        guard.try_lock().map_err(io::Error::other)?;
        storage.publish(&Snapshot::default(), snapshot.state)?;
        // Read the installed catalog and each table back before exposing it.
        storage.refresh(&mut Snapshot::default())?;
        install(&staging, destination)
    })();
    if let Err(error) = result {
        // Only remove the private directory created by this invocation.
        if let Err(cleanup) = fs::remove_dir_all(&staging) {
            eprintln!("oracle: could not remove {}: {cleanup}", staging.display());
        }
        return Err(error);
    }
    File::open(parent)?.sync_all()?;
    Ok(snapshot.generation)
}
