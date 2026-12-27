// Single-host failover. All members must see the same local directory,
// kernel locks and socket. Only the lock holder may publish or listen.
mod admission;
mod backup;
mod shared;
mod wire;
mod writers;
pub use backup::copy_snapshot;
pub use shared::{SharedClient, SharedReply};
pub use wire::{connect, connect_batch, connect_shared};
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
    limits: admission::Limits,
    member: u8,
    storage: Storage,
    committed: RwLock<Arc<Snapshot>>,
    writers: writers::Writers,
    publication: Mutex<File>,
}

impl Engine {
    fn snapshot(&self) -> Arc<Snapshot> {
        self.committed.read().unwrap().clone()
    }

    fn commit(
        &self,
        base: u64,
        state: State,
        turn: Option<writers::Turn<'_>>,
    ) -> Result<(), String> {
        // Explicit transactions and statements with implicit side effects
        // join here. Never re-enter a turn already held from snapshot time.
        let _turn = turn.unwrap_or_else(|| self.writers.enter());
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
    let limits = admission::Limits::load()?;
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
        limits,
        member,
        storage,
        committed: RwLock::new(Arc::new(current)),
        writers: writers::Writers::default(),
        publication: Mutex::new(publication),
    });
    for stream in listener.incoming() {
        let mut stream = stream?;
        let Some(slot) = engine.limits.sessions.reserve(1) else {
            // A stalled client must never block the accept loop.
            if stream.set_nonblocking(true).is_ok() {
                let _ = reply(
                    &mut stream,
                    "ORA-00018: maximum number of sessions exceeded",
                );
            }
            continue;
        };
        let engine = Arc::clone(&engine);
        if let Err(error) = std::thread::Builder::new().spawn(move || {
            // Release capacity before dropping the socket that signals EOF.
            let _slot = slot;
            if let Err(error) = handle(&mut stream, &engine) {
                eprintln!("oracle: client disconnected: {error}");
            }
        }) {
            eprintln!("oracle: cannot start session: {error}");
        }
    }
    Ok(())
}

fn handle(stream: &mut UnixStream, engine: &Engine) -> io::Result<()> {
    let timeout = Some(engine.limits.timeout);
    stream.set_read_timeout(timeout)?;
    stream.set_write_timeout(timeout)?;
    let mut input = BufReader::new(stream);
    let mut session = Session::default();
    let mut buffers = crate::sql::batch::ReplyBuffers::default();
    let mut scratch = String::new();
    let mut line = String::new();
    let mut first = true;
    let mut slot = None;
    loop {
        line.clear();
        let count = input.by_ref().take(MAX_REQUEST + 1).read_line(&mut line)?;
        if count == 0 {
            return Ok(());
        }
        if count as u64 > MAX_REQUEST || !line.ends_with('\n') {
            return Err(io::Error::other("oversized or incomplete request"));
        }
        if std::mem::take(&mut first) && line == shared::REQUEST {
            if engine.limits.shared_bytes == 0 {
                return input.get_mut().write_all(b"N");
            }
            slot = Some(shared::Slot::offer(
                input.get_ref(),
                engine.limits.shared_bytes,
            )?);
            continue;
        }
        if let Some(header) = line.strip_prefix("@batch ") {
            let result = wire::with_batch(header, &mut input, &mut scratch, |workers, body| {
                session.batch(body, workers, engine, &mut buffers)
            })?;
            match result {
                Ok(rows) => {
                    if !send_mapped(&mut slot, &mut input, &rows)? {
                        wire::write_batch_reply(input.get_mut(), &rows)?;
                    }
                }
                Err(error) => reply(input.get_mut(), &error)?,
            }
            buffers.trim();
        } else {
            let result = session.execute(line.trim(), engine);
            if result.starts_with("ORA-") || !send_mapped(&mut slot, &mut input, &[&result])? {
                reply(input.get_mut(), &result)?;
            }
        }
    }
}

fn send_mapped(
    slot: &mut Option<shared::Slot>,
    input: &mut BufReader<&mut UnixStream>,
    rows: &[&str],
) -> io::Result<bool> {
    match slot {
        Some(slot) => slot.send(input, rows),
        None => Ok(false),
    }
}

fn reply(socket: &mut UnixStream, result: &str) -> io::Result<()> {
    socket.write_all(&(result.len() as u64).to_be_bytes())?;
    socket.write_all(result.as_bytes())
}
