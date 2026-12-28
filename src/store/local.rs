//! Single-writer publication of a standalone catalog on Linux.
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

pub(super) const CATALOG: &str = "db.json";
const STAGING: &str = "db.json.next";

pub(super) fn open(root: &Path) -> io::Result<File> {
    fs::create_dir_all(root)?;
    let dir = File::open(root)?;
    if !dir.metadata()?.is_dir() {
        return Err(io::Error::other("standalone path is not a directory"));
    }
    match dir.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                format!("standalone directory already in use: {}", root.display()),
            ))
        }
        Err(std::fs::TryLockError::Error(error)) => return Err(error),
    }
    // A previous process may have stopped during directory creation.
    // Persist the full path even when all components now exist.
    for parent in fs::canonicalize(root)?.ancestors().skip(1) {
        File::open(parent)?.sync_all()?;
    }
    Ok(dir)
}

pub(super) fn publish(root: &Path, dir: &File, bytes: &[u8]) -> io::Result<()> {
    let pending = root.join(STAGING);
    // Only the lock holder may discard private staging from a failed run.
    match fs::remove_file(&pending) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut file = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&pending)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(pending, root.join(CATALOG))?;
    // Failure here leaves an uncertain outcome. The caller stops using the store.
    dir.sync_all()
}
