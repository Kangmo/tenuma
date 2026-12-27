// Each table has two slots per replica. Never overwrite a slot referenced
// by CURRENT. A single atomic rename decides the entire transaction.
use crate::sql::Sequences;
use crate::store::Db;
use bincode::Options;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct State {
    pub db: Db,
    pub sequences: Sequences,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
struct Blob {
    written: u64,
    slot: bool,
    size: u64,
    crc: u32,
}

#[derive(Serialize, Deserialize)]
struct Catalog {
    generation: u64,
    state: State, // catalog only, table bodies live in separate files
    tables: Vec<Blob>,
}

#[derive(Default)]
pub(super) struct Snapshot {
    pub generation: u64,
    pub state: State,
    tables: Vec<Blob>,
}

fn encode<T: Serialize>(value: &T) -> io::Result<Vec<u8>> {
    bincode::DefaultOptions::new()
        .serialize(value)
        .map_err(io::Error::other)
}

fn decode<T: DeserializeOwned>(bytes: &[u8]) -> io::Result<T> {
    bincode::DefaultOptions::new()
        .with_limit(bytes.len() as u64)
        .reject_trailing_bytes()
        .deserialize(bytes)
        .map_err(io::Error::other)
}

fn sync_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

// Four changed tables and the catalog have ten files across both copies.
// Bound both open handles and outstanding syncs for larger transactions.
const MAX_PENDING_FILES: usize = 10;

#[derive(Default)]
struct PendingWrites {
    files: Vec<File>,
}

impl PendingWrites {
    fn write(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut file = match File::create(path) {
            Ok(file) => file,
            Err(error)
                if !self.files.is_empty()
                    && matches!(error.raw_os_error(), Some(libc::EMFILE | libc::ENFILE)) =>
            {
                // Retry only an open that ran out of descriptors, after
                // synchronizing and closing our own outstanding handles.
                self.flush()?;
                File::create(path)?
            }
            Err(error) => return Err(error),
        };
        file.write_all(bytes)?;
        self.files.push(file);
        if self.files.len() == MAX_PENDING_FILES {
            self.flush()?;
        }
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        sync_files(&self.files)?;
        self.files.clear();
        Ok(())
    }
}

// Only inactive slots enter a group. Every started sync is joined, even
// on failure. No directory or manifest publication can race these writes.
fn sync_files(files: &[File]) -> io::Result<()> {
    let Some((first, rest)) = files.split_first() else {
        return Ok(());
    };
    std::thread::scope(|scope| {
        let mut jobs = Vec::with_capacity(rest.len());
        let mut result = Ok(());
        for file in rest {
            match std::thread::Builder::new().spawn_scoped(scope, move || file.sync_all()) {
                Ok(job) => jobs.push(job),
                // Thread exhaustion changes parallelism, never durability.
                Err(_) => result = result.and(file.sync_all()),
            }
        }
        result = result.and(first.sync_all());
        for job in jobs {
            let synced = job
                .join()
                .unwrap_or_else(|_| Err(io::Error::other("file synchronization worker failed")));
            result = result.and(synced);
        }
        result
    })
}

pub(super) struct Storage {
    root: PathBuf,
    replicas: [PathBuf; 2],
}

impl Storage {
    pub fn existing(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
            replicas: [root.join("copy0"), root.join("copy1")],
        }
    }

    pub fn open(root: &Path) -> io::Result<Self> {
        let storage = Self::existing(root);
        for path in &storage.replicas {
            fs::create_dir_all(path)?;
        }
        Ok(storage)
    }

    fn write_pair<T: Serialize>(
        &self,
        pending: &mut PendingWrites,
        name: &str,
        slot: bool,
        written: u64,
        value: &T,
    ) -> io::Result<Blob> {
        let bytes = encode(value)?;
        let file = format!("{name}.{}", u8::from(slot));
        for replica in &self.replicas {
            pending.write(&replica.join(&file), &bytes)?;
        }
        Ok(Blob {
            written,
            slot,
            size: bytes.len() as u64,
            crc: crc32fast::hash(&bytes),
        })
    }

    fn read_pair<T: DeserializeOwned>(&self, name: &str, blob: Blob) -> io::Result<T> {
        let file = format!("{name}.{}", u8::from(blob.slot));
        for replica in &self.replicas {
            let path = replica.join(&file);
            if let Ok(bytes) = fs::read(&path) {
                if bytes.len() as u64 == blob.size && crc32fast::hash(&bytes) == blob.crc {
                    return decode(&bytes);
                }
            }
            eprintln!("oracle: missing or corrupt {}", path.display());
        }
        Err(io::Error::other(format!("no valid replica for {file}")))
    }

    // All refreshes hold a shared publication lock. A slow reader cannot
    // race a writer recycling the inactive slot two generations later.
    pub fn refresh(&self, current: &mut Snapshot) -> io::Result<bool> {
        let head = self.root.join("CURRENT");
        if !head.try_exists()? {
            if current.generation != 0 || self.root.join("initialized").try_exists()? {
                return Err(io::Error::other("missing CURRENT"));
            }
            return Ok(false);
        }
        let bytes = fs::read(head)?;
        let (magic, generation, catalog, crc): ([u8; 4], u64, Blob, u32) = decode(&bytes)?;
        if magic != *b"OR01"
            || generation == 0
            || generation < current.generation
            || crc32fast::hash(&encode(&(magic, generation, catalog))?) != crc
        {
            return Err(io::Error::other("invalid CURRENT"));
        }
        if generation == current.generation {
            return Ok(false);
        }
        let mut next: Catalog = self.read_pair("catalog", catalog)?;
        if next.generation != generation || !next.state.db.tables.is_empty() {
            return Err(io::Error::other("invalid catalog"));
        }
        for (index, blob) in next.tables.iter().enumerate() {
            let table = if current.tables.get(index) == Some(blob) {
                current.state.db.tables[index].clone()
            } else {
                self.read_pair(&format!("table-{index}"), *blob)?
            };
            next.state.db.tables.push(table);
        }
        *current = Snapshot {
            generation,
            state: next.state,
            tables: next.tables,
        };
        Ok(true)
    }

    // Called only by the elected writer under the exclusive publication lock.
    pub fn publish(&self, previous: &Snapshot, mut state: State) -> io::Result<Snapshot> {
        let generation = previous
            .generation
            .checked_add(1)
            .ok_or_else(|| io::Error::other("generation exhausted"))?;
        let mut pending = PendingWrites::default();
        let bodies = std::mem::take(&mut state.db.tables);
        let mut tables = Vec::with_capacity(bodies.len());
        for (index, table) in bodies.iter().enumerate() {
            if previous
                .state
                .db
                .tables
                .get(index)
                .is_some_and(|old| Arc::ptr_eq(old, table))
            {
                tables.push(previous.tables[index]);
            } else {
                let slot = previous.tables.get(index).is_some_and(|old| !old.slot);
                tables.push(self.write_pair(
                    &mut pending,
                    &format!("table-{index}"),
                    slot,
                    generation,
                    table,
                )?);
            }
        }
        let mut catalog = Catalog {
            generation,
            state,
            tables,
        };
        let blob = self.write_pair(
            &mut pending,
            "catalog",
            generation % 2 != 0,
            generation,
            &catalog,
        )?;
        pending.flush()?;
        for dir in &self.replicas {
            File::open(dir)?.sync_all()?;
        }
        let magic = *b"OR01";
        let crc = crc32fast::hash(&encode(&(magic, generation, blob))?);
        let temp = self.root.join("CURRENT.next");
        sync_write(&temp, &encode(&(magic, generation, blob, crc))?)?;
        fs::rename(temp, self.root.join("CURRENT"))?;
        if previous.generation == 0 {
            sync_write(&self.root.join("initialized"), b"OR01")?;
        }
        File::open(&self.root)?.sync_all()?;
        catalog.state.db.tables = bodies;
        Ok(Snapshot {
            generation,
            state: catalog.state,
            tables: catalog.tables,
        })
    }
}
