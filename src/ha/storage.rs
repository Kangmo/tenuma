// Each table has two slots per replica. Never overwrite a slot referenced
// by CURRENT. A single atomic rename decides the entire transaction.
use crate::sql::Sequences;
use crate::store::Db;
use bincode::Options;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
mod images;
use images::Image;
#[cfg(test)]
mod tests;

const FULL: [u8; 4] = *b"OR01";
const WITH_SUFFIX: [u8; 4] = *b"OR02";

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
struct Catalog<T> {
    generation: u64,
    state: State, // catalog only, table bodies live in separate files
    tables: Vec<T>,
}

#[derive(Default)]
pub(super) struct Snapshot {
    pub generation: u64,
    pub state: State,
    tables: Vec<Image>,
    // Local to one elected writer. A restarted or promoted writer can
    // find inactive files left by a commit that never synced their names.
    replica_names_synced: bool,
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
// The final group may also include one private publication marker.
const MAX_REPLICA_FILES: usize = 10;

struct PendingWrites {
    files: Vec<File>,
    sync_directories: bool,
}

impl PendingWrites {
    fn open_with_flush(&mut self, open: impl Fn() -> io::Result<File>) -> io::Result<File> {
        match open() {
            Err(error)
                if !self.files.is_empty()
                    && matches!(error.raw_os_error(), Some(libc::EMFILE | libc::ENFILE)) =>
            {
                // Retry only an exhausted open. A failed sync is terminal.
                self.flush()?;
                open()
            }
            result => result,
        }
    }

    fn open_slot(&mut self, path: &Path) -> io::Result<File> {
        // Without O_CREAT a successful open cannot add a directory entry.
        // Once we need a directory barrier, later opens can create directly.
        if !self.sync_directories {
            let existing =
                self.open_with_flush(|| File::options().write(true).truncate(true).open(path));
            match existing {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    self.sync_directories = true;
                }
                result => return result,
            }
        }
        self.open_with_flush(|| File::create(path))
    }

    fn write(&mut self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        if self.files.len() == MAX_REPLICA_FILES {
            self.flush()?;
        }
        let mut file = self.open_slot(path)?;
        file.write_all(bytes)?;
        self.files.push(file);
        Ok(())
    }

    fn finish(&mut self, replicas: &[PathBuf; 2], temp: &Path, manifest: &[u8]) -> io::Result<()> {
        // Recovery reads only CURRENT. For established slots, a fresh private
        // marker can sync with the last group. Rename still waits for all.
        if !self.sync_directories {
            match self.open_with_flush(|| File::create_new(temp)) {
                Ok(mut file) => {
                    file.write_all(manifest)?;
                    self.files.push(file);
                    return self.flush();
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }

        // New replica names need durable directory entries. Also finish all
        // replicas before reusing a marker left by a previous publisher.
        self.flush()?;
        if self.sync_directories {
            for dir in replicas {
                let file = self.open_with_flush(|| File::open(dir))?;
                self.files.push(file);
            }
            self.flush()?;
        }
        sync_write(temp, manifest)
    }

    fn flush(&mut self) -> io::Result<()> {
        sync_files(&self.files)?;
        self.files.clear();
        Ok(())
    }
}

// A group holds unpublished files or replica directories. Join every
// started sync even on failure before returning to the publisher.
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

    fn write_pair(
        &self,
        pending: &mut PendingWrites,
        name: &str,
        slot: bool,
        written: u64,
        bytes: &[u8],
    ) -> io::Result<Blob> {
        let file = format!("{name}.{}", u8::from(slot));
        for replica in &self.replicas {
            pending.write(&replica.join(&file), bytes)?;
        }
        Ok(Blob {
            written,
            slot,
            size: bytes.len() as u64,
            crc: crc32fast::hash(bytes),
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
        if !matches!(magic, FULL | WITH_SUFFIX)
            || catalog.written != generation
            || catalog.slot != (generation % 2 != 0)
            || generation == 0
            || generation < current.generation
            || crc32fast::hash(&encode(&(magic, generation, catalog))?) != crc
        {
            return Err(io::Error::other("invalid CURRENT"));
        }
        if generation == current.generation {
            return Ok(false);
        }
        let mut next: Catalog<Image> = if magic == FULL {
            let old: Catalog<Blob> = self.read_pair("catalog", catalog)?;
            Catalog {
                generation: old.generation,
                state: old.state,
                tables: old.tables.into_iter().map(Image::full).collect(),
            }
        } else {
            self.read_pair("catalog", catalog)?
        };
        if next.generation != generation || !next.state.db.tables.is_empty() {
            return Err(io::Error::other("invalid catalog"));
        }
        for (index, image) in next.tables.iter().enumerate() {
            let table = if current.tables.get(index) == Some(image) {
                current.state.db.tables[index].clone()
            } else {
                image.load(self, index)?
            };
            next.state.db.tables.push(table);
        }
        *current = Snapshot {
            generation,
            state: next.state,
            tables: next.tables,
            replica_names_synced: false,
        };
        Ok(true)
    }

    // Called only by the elected writer under the exclusive publication lock.
    pub fn publish(&self, previous: &Snapshot, mut state: State) -> io::Result<Snapshot> {
        let generation = previous
            .generation
            .checked_add(1)
            .ok_or_else(|| io::Error::other("generation exhausted"))?;
        let mut pending = PendingWrites {
            files: Vec::new(),
            sync_directories: !previous.replica_names_synced,
        };
        let bodies = std::mem::take(&mut state.db.tables);
        let mut tables = Vec::with_capacity(bodies.len());
        for (index, table) in bodies.iter().enumerate() {
            let prior = previous
                .tables
                .get(index)
                .copied()
                .zip(previous.state.db.tables.get(index));
            tables.push(self.write_table(&mut pending, index, generation, prior, table)?);
        }
        // bincode encodes a struct as its fields in order. Keep the original
        // catalog layout whenever every table has a single full image.
        let (magic, bytes) = match tables
            .iter()
            .map(Image::single_blob)
            .collect::<Option<Vec<_>>>()
        {
            Some(full) => (FULL, encode(&(generation, &state, full))?),
            None => (WITH_SUFFIX, encode(&(generation, &state, &tables))?),
        };
        let blob = self.write_pair(
            &mut pending,
            "catalog",
            generation % 2 != 0,
            generation,
            &bytes,
        )?;
        let crc = crc32fast::hash(&encode(&(magic, generation, blob))?);
        let temp = self.root.join("CURRENT.next");
        let manifest = encode(&(magic, generation, blob, crc))?;
        pending.finish(&self.replicas, &temp, &manifest)?;
        fs::rename(temp, self.root.join("CURRENT"))?;
        if previous.generation == 0 {
            sync_write(&self.root.join("initialized"), b"OR01")?;
        }
        File::open(&self.root)?.sync_all()?;
        state.db.tables = bodies;
        Ok(Snapshot {
            generation,
            state,
            tables,
            replica_names_synced: true,
        })
    }
}
