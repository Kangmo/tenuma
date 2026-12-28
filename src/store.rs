// store.rs — resident tables with optional JSON persistence.
mod json;
mod local;
mod lookup;
mod partition;
pub(crate) use partition::{Partition, Replacement, Undo};
pub(crate) use lookup::{Lookups, Probe, ProbeGroup};
use crate::sql::ast::*;
use std::fs::File;
use std::sync::atomic::{AtomicBool, Ordering};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default)]
pub struct Db {
    pub tables: Vec<Arc<Table>>,
    /// Session-scoped view definitions (name, query). Not persisted.
    pub views: Vec<(String, crate::sql::ast::Statement)>,
    /// Session-scoped PL/SQL routines (name, definition). Not persisted.
    pub routines: Vec<crate::sql::plsql::PlRoutine>,
    /// Session-scoped synonyms: alias -> target table name.
    pub synonyms: Vec<(String, String)>,
    /// Session-scoped object type registrations: name -> kind (OBJECT / TABLE OF).
    pub types: Vec<(String, String)>,
    /// Positional column renames for views, keyed by view name.
    /// In-memory only (views are session-scoped); excluded from the
    /// serialized catalog so older catalogs decode unchanged.
    #[serde(skip)]
    pub view_columns: Vec<(String, Vec<String>)>,
}

impl Db {
    /// Follow synonym chains (with a cycle guard) to the real table name.
    fn resolve_name<'a>(&'a self, name: &'a str) -> &'a str {
        let mut current = name;
        for _ in 0..16 {
            match self.synonyms.iter().find(|(alias, _)| alias.eq_ignore_ascii_case(&current)) {
                Some((_, target)) => current = target,
                None => break,
            }
        }
        current
    }
    pub fn table(&self, name: &str) -> Option<&Table> {
        self.version(name).map(Arc::as_ref)
    }
    pub(crate) fn table_slot(&self, name: &str) -> Option<usize> {
        let resolved = self.resolve_name(name);
        self.tables.iter().position(|t| t.name.eq_ignore_ascii_case(resolved))
    }
    pub fn table_mut(&mut self, name: &str) -> Option<&mut Table> {
        let pos = self.table_slot(name)?;
        Some(Arc::make_mut(&mut self.tables[pos]))
    }
    pub fn add_table(&mut self, t: Table) { self.tables.push(Arc::new(t)); }
    pub fn remove_table(&mut self, name: &str) -> bool {
        let before = self.tables.len();
        self.tables.retain(|t| t.name != name);
        before != self.tables.len()
    }
    pub fn count(&self) -> usize { self.tables.len() }
}

pub(crate) enum CommitError {
    Reference(String),
    Storage(std::io::Error),
}

#[derive(Default)]
pub struct Store {
    // HA validates the final transaction at its own publication boundary.
    pub(crate) managed_transaction: bool,
    pub(crate) lookups: Lookups,
    // Local policy only. Never persisted in a database snapshot.
    pub(crate) reply_limit: Option<usize>,
    pub db: Db,
    /// None means volatile. No path, file access or JSON codec in this mode.
    root: Option<PathBuf>,
    directory: Option<File>,
    publication_failed: AtomicBool,
    transaction: Option<Db>,
    savepoints: Vec<(String, Db)>,
}

impl Store {
    pub fn memory() -> Self {
        Self::default()
    }

    pub fn new(root: impl AsRef<std::path::Path>) -> Self {
        Self { root: Some(root.as_ref().to_path_buf()), ..Self::default() }
    }

    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// Fence the directory, then parse both inputs before changing live state.
    pub fn load(&mut self) -> std::io::Result<()> {
        let Some(root) = &self.root else { return Ok(()) };
        let lock = if self.directory.is_none() { Some(local::open(root)?) } else { None };
        let database = json::read(&root.join(local::CATALOG))?;
        let transaction = json::read(&root.join("journal.json"))?;
        self.db = database.unwrap_or_default();
        self.transaction = transaction;
        self.savepoints.clear();
        if lock.is_some() {
            self.directory = lock;
        }
        self.publication_failed.store(false, Ordering::Relaxed);
        Ok(())
    }

    pub fn check_persistence(&self) -> std::io::Result<()> {
        if self.publication_failed.load(Ordering::Relaxed) {
            Err(std::io::Error::other("standalone publication failed. Reopen the store to determine the committed state"))
        } else if self.root.is_some() && self.directory.is_none() {
            Err(std::io::Error::other("load the standalone store before use"))
        } else {
            Ok(())
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        if self.root.is_some() && self.transaction.is_some() {
            return Err(std::io::Error::other("use commit to publish an active transaction"));
        }
        self.save_database(&self.db)
    }

    pub(crate) fn save_database(&self, db: &Db) -> std::io::Result<()> {
        let Some(root) = &self.root else { return Ok(()) };
        self.check_persistence()?;
        let dir = self.directory.as_ref().expect("loaded standalone directory");
        let result = json::encode(db).and_then(|bytes| local::publish(root, dir, bytes.as_bytes()));
        if result.is_err() {
            self.publication_failed.store(true, Ordering::Relaxed);
        }
        result
    }

    /// Explicit snapshots share tables until the first mutation of each table.
    pub fn begin(&mut self) {
        self.try_begin();
    }

    pub(crate) fn try_begin(&mut self) -> bool {
        if self.transaction.is_some() {
            return false;
        }
        // A savepoint from a standalone statement cannot rewind the
        // database past the start of this transaction.
        self.savepoints.clear();
        self.transaction = Some(self.db.clone());
        true
    }

    pub(crate) fn local_autocommit(&self) -> bool {
        !self.managed_transaction && self.transaction.is_none()
    }

    /// SQL stages changes before publication. Explicit transactions defer persistence.
    pub(crate) fn finish_statement(&self) -> std::io::Result<()> {
        if self.transaction.is_none() { self.save()?; }
        Ok(())
    }

    pub fn commit(&mut self) -> std::io::Result<()> {
        self.commit_checked().map_err(|error| match error {
            CommitError::Reference(message) => {
                std::io::Error::new(std::io::ErrorKind::InvalidData, message)
            }
            CommitError::Storage(error) => error,
        })
    }

    pub(crate) fn commit_checked(&mut self) -> Result<(), CommitError> {
        crate::sql::validate_database(&self.db).map_err(CommitError::Reference)?;
        self.save_database(&self.db).map_err(CommitError::Storage)?;
        self.transaction = None;
        self.savepoints.clear();
        Ok(())
    }

    pub fn savepoint(&mut self, name: &str) {
        self.savepoints.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
        self.savepoints.push((name.to_string(), self.db.clone()));
    }

    pub fn rollback_to_savepoint(&mut self, name: &str) -> bool {
        let Some(pos) = self.savepoints.iter().rposition(|(n, _)| n.eq_ignore_ascii_case(name))
            else { return false };
        self.db = self.savepoints[pos].1.clone();
        self.savepoints.truncate(pos + 1);
        self.finish_statement().is_ok()
    }

    pub fn rollback(&mut self) -> std::io::Result<()> {
        if let Some(snapshot) = self.transaction.take() {
            self.db = snapshot;
            self.save()?;
        }
        self.savepoints.clear();
        Ok(())
    }

    pub fn mutate(&mut self, f: impl FnOnce(&mut Db)) -> std::io::Result<()> {
        self.check_persistence()?;
        self.begin();
        f(&mut self.db);
        Ok(())
    }
}

/// Encode a standalone catalog. Use Store::save for fallible persistence.
pub fn encode_db(db: &Db) -> String {
    json::encode(db).expect("database contains a value that JSON cannot represent")
}

#[cfg(test)]
mod store_tests {
    use super::*;
    #[test]
    fn encode_parse_roundtrip() {
        let db = Db { synonyms: Vec::new(), types: Vec::new(), tables: vec![Arc::new(Table { name: "items".into(),
            cols: vec![Column { name: "id".into(), ty: ColTy::Int, len: 0, ..Default::default() }, Column { name: "label".into(), ty: ColTy::Text, len: 0, ..Default::default() }],
            rows: vec![vec![Value::Int(2), Value::Text("BETA".into())]], ..Default::default() })],
            views: Vec::new(), routines: Vec::new(), view_columns: Vec::new() };
        let enc = encode_db(&db);
        println!("ENC: {}", enc);
        let parsed = json::parse_db(&enc).unwrap();
        println!("PARSED tables={}", parsed.tables.len());
        assert_eq!(parsed.tables.len(), 1, "parsed tables: {:?}", parsed.tables);
        assert_eq!(parsed.tables[0].name, "items");
        assert_eq!(parsed.tables[0].rows.len(), 1);
    }
}

impl Store {
    /// Seed the ORACLE_USERS table (SYS/SYSTEM/SCOTT/OE/HR/APPS) on first run.
    pub fn seed_users(&mut self) -> std::io::Result<()> {
        if self.db.table("ORACLE_USERS").is_none() {
            self.db.add_table(crate::sql::ast::Table {
                name: "ORACLE_USERS".into(),
                constraints: Default::default(),
                cols: vec![
                    Column { name: "username".into(), ty: ColTy::Text, len: 0, ..Default::default() },
                    Column { name: "password".into(), ty: ColTy::Text, len: 0, ..Default::default() },
                ],
                rows: vec![
                    vec![Value::Text("SYS".into()), Value::Text("ORACLE".into())],
                    vec![Value::Text("SYSTEM".into()), Value::Text("SYSTEM".into())],
                    vec![Value::Text("SCOTT".into()), Value::Text("TIGER".into())],
                    vec![Value::Text("OE".into()), Value::Text("OE".into())],
                    vec![Value::Text("HR".into()), Value::Text("HR".into())],
                    vec![Value::Text("APPS".into()), Value::Text("MANAGER".into())],
                ],
            });
            self.finish_statement()?;
        }
        Ok(())
    }
}

/// Consecutive grid hits need neither a position array nor a probe buffer.
#[derive(Clone, Copy)]
pub(crate) enum Hits<'a> {
    Slice(&'a [usize]),
    Run { start: u32, len: u32 },
}

impl Hits<'_> {
    pub(crate) fn len(self) -> usize {
        match self {
            Self::Slice(rows) => rows.len(),
            Self::Run { len, .. } => len as usize,
        }
    }
}

/// A source-order cursor over either the table or an index bucket.
/// The native projection can finish on the last hit without probing EOF.
#[derive(Clone)]
pub(crate) struct Positions<'a> {
    indices: std::ops::Range<usize>,
    hits: Option<Hits<'a>>,
}

pub(crate) fn positions(len: usize, hits: Option<Hits<'_>>) -> Positions<'_> {
    Positions {
        indices: 0..hits.map_or(len, Hits::len),
        hits,
    }
}

impl Positions<'_> {
    pub(crate) fn total(&self) -> usize {
        self.indices.end
    }
}

impl Iterator for Positions<'_> {
    type Item = usize;

    fn next(&mut self) -> Option<usize> {
        let i = self.indices.next()?;
        Some(match self.hits {
            None => i,
            Some(Hits::Slice(rows)) => rows[i],
            Some(Hits::Run { start, .. }) => start as usize + i,
        })
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.indices.size_hint()
    }
}

impl ExactSizeIterator for Positions<'_> {}

#[test]
fn candidate_cursor_keeps_original_bound_and_remaining_count() {
    let mut full = positions(3, None);
    assert_eq!((full.total(), full.len()), (3, 3));
    assert_eq!(full.next(), Some(0));
    assert_eq!((full.total(), full.len()), (3, 2));
    assert_eq!(full.collect::<Vec<_>>(), [1, 2]);
    let mut bucket = positions(10, Some(Hits::Slice(&[3, 8])));
    assert_eq!(bucket.next(), Some(3));
    assert_eq!((bucket.total(), bucket.len()), (2, 1));
    assert_eq!(bucket.next(), Some(8));
    assert_eq!((bucket.total(), bucket.len()), (2, 0));
    assert_eq!(bucket.next(), None);
    assert_eq!(positions(10, Some(Hits::Slice(&[]))).total(), 0);
    let mut run = positions(10, Some(Hits::Run { start: 4, len: 3 }));
    assert_eq!(run.next(), Some(4));
    assert_eq!((run.total(), run.len()), (3, 2));
    assert_eq!(run.collect::<Vec<_>>(), [5, 6]);
}
