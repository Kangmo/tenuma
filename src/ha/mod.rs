// Single-host failover. All members must see the same local directory,
// kernel locks and socket. Only the lock holder may publish or listen.
mod backup;
pub use backup::copy_snapshot;
mod storage;
mod transaction;

use std::fs::{self, File, TryLockError};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use storage::{Snapshot, State, Storage};
use transaction::Session;

const POLL: Duration = Duration::from_millis(25);
const MAX_REQUEST: u64 = 16 * 1024 * 1024;

struct Engine {
    _writer: File,
    member: u8,
    storage: Storage,
    committed: RwLock<Arc<Snapshot>>,
    publication: Mutex<File>,
}

impl Engine {
    fn snapshot(&self) -> Arc<Snapshot> {
        self.committed.read().unwrap().clone()
    }

    fn commit(&self, base: u64, state: State) -> Result<(), String> {
        let guard = self.publication.lock().unwrap();
        let previous = self.snapshot();
        if previous.generation != base {
            return Err("ORA-08177: serialization conflict, transaction rolled back".into());
        }
        // A directory sync failure after rename has an indeterminate outcome.
        // Fail stop, so the next writer reconciles CURRENT before serving.
        let result = guard
            .lock()
            .and_then(|_| self.storage.publish(&previous, state))
            .and_then(|next| {
                guard.unlock()?;
                Ok(next)
            });
        match result {
            Ok(next) => {
                *self.committed.write().unwrap() = Arc::new(next);
                Ok(())
            }
            Err(error) => {
                eprintln!("oracle: publication failure: {error}");
                std::process::exit(1)
            }
        }
    }
}

fn lock_file(path: &Path) -> io::Result<File> {
    File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
}

pub fn serve(root: &Path, member: u8) -> io::Result<()> {
    if member > 1 || !root.is_dir() {
        return Err(io::Error::other(
            "use an existing HA directory and member 0 or 1",
        ));
    }
    let identity = lock_file(&root.join(format!("member-{member}.lock")))?;
    identity.try_lock().map_err(io::Error::other)?;
    let writer = lock_file(&root.join("writer.lock"))?;
    let publication = lock_file(&root.join("publication.lock"))?;
    let storage = Storage::open(root)?;
    let mut current = Snapshot::default();
    let mut announced = false;
    loop {
        match writer.try_lock() {
            Ok(()) => break,
            Err(TryLockError::Error(e)) => return Err(e),
            Err(TryLockError::WouldBlock) => {}
        }
        publication.lock_shared()?;
        let changed = storage.refresh(&mut current)?;
        publication.unlock()?;
        if changed || !announced {
            eprintln!("standby member={member} generation={}", current.generation);
            announced = true;
        }
        std::thread::park_timeout(POLL);
    }

    publication.lock()?;
    storage.refresh(&mut current)?;
    if current.generation == 0 {
        current = storage.publish(&current, State::default())?;
    }
    publication.unlock()?;
    let path = root.join("primary.sock");
    if path.try_exists()? {
        if !fs::symlink_metadata(&path)?.file_type().is_socket() {
            return Err(io::Error::other("refusing to replace non-socket"));
        }
        fs::remove_file(&path)?;
    }
    let listener = UnixListener::bind(&path)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    eprintln!("primary member={member} generation={}", current.generation);
    let engine = Arc::new(Engine {
        _writer: writer,
        member,
        storage,
        committed: RwLock::new(Arc::new(current)),
        publication: Mutex::new(publication),
    });
    for stream in listener.incoming() {
        let stream = stream?;
        let engine = Arc::clone(&engine);
        if let Err(error) = std::thread::Builder::new().spawn(move || {
            if let Err(error) = handle(stream, &engine) {
                eprintln!("oracle: client disconnected: {error}");
            }
        }) {
            eprintln!("oracle: cannot start session: {error}");
        }
    }
    Ok(())
}

fn handle(stream: UnixStream, engine: &Engine) -> io::Result<()> {
    let mut input = BufReader::new(stream);
    let mut session = Session::default();
    let mut line = String::new();
    loop {
        line.clear();
        let count = input.by_ref().take(MAX_REQUEST + 1).read_line(&mut line)?;
        if count == 0 {
            return Ok(());
        }
        if count as u64 > MAX_REQUEST || !line.ends_with('\n') {
            return Err(io::Error::other("oversized or incomplete request"));
        }
        let result = session.execute(line.trim(), engine);
        let socket = input.get_mut();
        socket.write_all(&(result.len() as u64).to_be_bytes())?;
        socket.write_all(result.as_bytes())?;
    }
}

pub fn connect(root: &Path) -> io::Result<()> {
    let mut socket = UnixStream::connect(root.join("primary.sock"))?;
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        writeln!(socket, "{line}")?;
        let mut length = [0; 8];
        socket.read_exact(&mut length)?;
        let size = u64::from_be_bytes(length);
        if io::copy(&mut (&socket).take(size), &mut out)? != size {
            return Err(io::Error::other("incomplete response"));
        }
        writeln!(out)?;
        out.flush()?;
    }
    Ok(())
}
