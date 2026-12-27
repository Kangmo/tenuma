// store.rs — resident tables with optional JSON persistence.
mod lookup;
mod partition;
pub(crate) use partition::{Partition, Replacement, Undo};
pub(crate) use lookup::{Lookups, Probe, ProbeGroup};
use crate::sql::ast::*;
use std::fs;
use std::path::PathBuf;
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
    pub root: Option<PathBuf>,
    transaction: Option<Db>,
    savepoints: Vec<(String, Db)>,
}

impl Store {
    pub fn memory() -> Self {
        Self::default()
    }

    pub fn new(root: impl AsRef<std::path::Path>) -> Self {
        let root = root.as_ref().to_path_buf();
        fs::create_dir_all(&root).ok();
        Self { root: Some(root), ..Self::default() }
    }

    pub fn load(&mut self) {
        let Some(root) = &self.root else { return };
        if let Ok(txt) = fs::read_to_string(root.join("db.json")) {
            if let Ok(db) = parse_db(&txt) { self.db = db; }
        }
        self.savepoints.clear();
        self.transaction = fs::read_to_string(root.join("journal.json"))
            .ok().and_then(|txt| parse_db(&txt).ok());
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(root) = &self.root {
            fs::write(root.join("db.json"), encode_db(&self.db))?;
        }
        Ok(())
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
        self.save().map_err(CommitError::Storage)?;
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
        self.begin();
        f(&mut self.db);
        self.save()
    }
}

fn encode_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn encode_val(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Int(n) => n.to_string(),
        Value::Float(f) => format!("{}", f),
        Value::Text(s) => encode_str(s),
        Value::Bool(b) => b.to_string(),
    }
}

fn encode_table(t: &Table) -> String {
    let mut cols = String::from("[");
    for (i, c) in t.cols.iter().enumerate() {
        if i > 0 { cols.push(','); }
        let tycode = match c.ty { ColTy::Int => 0, ColTy::Float => 1, ColTy::Text => 2, ColTy::Date => 3 };
        cols.push('['); cols.push('"'); cols.push_str(&c.name); cols.push('"');
        cols.push_str(&format!(",{},{}", tycode, c.len));
        let flags: u8 = (c.not_null as u8) | ((c.unique as u8) << 1) | ((c.primary_key as u8) << 2);
        cols.push_str(&format!(",{}", flags)); cols.push(']');
    }
    cols.push(']');
    let mut rows = String::from("[");
    for (i, r) in t.rows.iter().enumerate() {
        if i > 0 { rows.push(','); }
        rows.push('[');
        for (j, v) in r.iter().enumerate() {
            if j > 0 { rows.push(','); }
            rows.push_str(&encode_val(v));
        }
        rows.push(']');
    }
    rows.push(']');
    format!("{{\"name\":{},\"cols\":{},\"rows\":{}}}", encode_str(&t.name), cols, rows)
}

pub fn encode_db(db: &Db) -> String {
    let mut out = String::from("{");
    for (i, t) in db.tables.iter().enumerate() {
        if i > 0 { out.push(','); }
        out.push_str(&format!("{}:{}", encode_str(&t.name), encode_table(t)));
    }
    out.push('}');
    out
}

fn parse_db(txt: &str) -> std::io::Result<Db> {
    let b = txt.as_bytes();
    let mut i = 0usize;
    let mut tables = Vec::new();
    loop {
        // skip non-structural chars until a '"' key or '}'
        while i < b.len() && b[i] != b'"' && b[i] != b'}' && b[i] != b',' { i += 1; }
        match b.get(i) {
            None => break,
            Some(b'}') => break,
            Some(b',') => { i += 1; continue; }
            Some(b'"') => {}
            _ => { i += 1; continue; }
        }
        let key = parse_json_string(b, &mut i).unwrap_or_default();
        // expect ':'
        while i < b.len() && b[i].is_ascii_whitespace() { i += 1; }
        if b.get(i) != Some(&b':') { i += 1; continue; }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() { i += 1; }
        if b.get(i) != Some(&b'{') { i += 1; continue; }
        let start = i;
        let mut depth = 0;
        while i < b.len() {
            match b[i] {
                b'{' => depth += 1,
                b'}' => { depth -= 1; if depth == 0 { i += 1; break; } }
                _ => {}
            }
            i += 1;
        }
        let val = &txt[start..i];
        if let Ok(t) = decode_table(val) { tables.push(Arc::new(t)); }
    }
    Ok(Db { tables, views: Vec::new(), routines: Vec::new(), synonyms: Vec::new(), types: Vec::new() })
}

fn parse_json_string(b: &[u8], i: &mut usize) -> Option<String> {
    if b.get(*i) != Some(&b'"') { return None; }
    *i += 1;
    let mut s = String::new();
    while *i < b.len() && b[*i] != b'"' {
        if b[*i] == b'\\' && *i + 1 < b.len() {
            match b[*i + 1] {
                b'n' => s.push('\n'),
                b'r' => s.push('\r'),
                b't' => s.push('\t'),
                b'"' => s.push('"'),
                b'\\' => s.push('\\'),
                other => s.push(other as char),
            }
            *i += 2;
        } else {
            s.push(b[*i] as char);
            *i += 1;
        }
    }
    *i += 1;
    Some(s)
}

fn skip_ws(b: &[u8], i: &mut usize) {
    while b.get(*i).map(|c| c.is_ascii_whitespace()).unwrap_or(false) { *i += 1; }
}

fn decode_val(s: &str, ty: ColTy) -> Value {
    let s = s.trim();
    if s == "null" { return Value::Null; }
    match ty {
        ColTy::Int => Value::Int(s.parse::<i64>().unwrap_or(0)),
        ColTy::Float => Value::Float(s.parse::<f64>().unwrap_or(0.0)),
        ColTy::Text | ColTy::Date => Value::Text(s.trim_matches('"').to_string()),
    }
}

fn parse_col(s: &str) -> Column {
    let s = s.trim().trim_start_matches('[').trim_end_matches(']').trim();
    let mut parts = s.split(',');
    let name = parts.next().unwrap_or("").trim_matches('"').to_string();
    // tycode and length are distinct fields; the old if/else-if chain
    // consumed the length as a second tycode probe (Float columns decoded
    // as Text with len lost).
    let ty = match parts.next().map(|x| x.trim()).unwrap_or("2") {
        "0" => ColTy::Int,
        "1" => ColTy::Float,
        "3" => ColTy::Date,
        _ => ColTy::Text,
    };
    let len = parts.next().and_then(|x| x.trim().parse::<usize>().ok()).unwrap_or(0);
    // Fourth field (when present): constraint flag bitmask
    // 1 = NOT NULL, 2 = UNIQUE, 4 = PRIMARY KEY.
    let flags = parts.next().and_then(|x| x.trim().parse::<u8>().ok()).unwrap_or(0);
    Column { name, ty, len, not_null: flags & 1 != 0, unique: flags & 2 != 0,
             primary_key: flags & 4 != 0, ..Default::default() }
}

fn parse_row(s: &str, cols: &[Column]) -> Vec<Value> {
    let inner = s.trim().trim_start_matches('[').trim_end_matches(']').trim();
    if inner.is_empty() { return Vec::new(); }
    let mut vals = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    for (idx, ch) in inner.char_indices() {
        match ch { '[' => depth += 1, ']' => depth -= 1, ',' if depth == 0 => {
            let ty = cols.get(vals.len()).map(|c| c.ty.clone()).unwrap_or(ColTy::Text);
            vals.push(decode_val(&inner[start..idx], ty));
            start = idx + 1;
        } _ => {} }
    }
    let last = cols.last().map(|c| c.ty.clone()).unwrap_or(ColTy::Text);
    vals.push(decode_val(&inner[start..], last));
    vals
}

fn split_top_level_groups(s: &str, open: char, close: char) -> Vec<String> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut depth = 0i32;
    let mut i = 0usize;
    while i < b.len() {
        match b[i] {
            b'[' | b'{' | b'(' => { if depth == 0 { start = i; } depth += 1; }
            b']' | b'}' | b')' => { depth -= 1; if depth == 0 { out.push(s[start..i + 1].to_string()); start = i + 1; } }
            b',' => { if depth == 0 { out.push(s[start..i].to_string()); start = i + 1; } }
            _ => {}
        }
        i += 1;
    }
    if start < s.len() { out.push(s[start..].to_string()); }
    out
}

fn decode_table(txt: &str) -> std::io::Result<Table> {
    let mut rest = txt.trim();
    if let Some(k) = rest.find('{') { rest = &rest[k..]; }
    let name = rest.find("\"name\"").and_then(|p| {
        let seg = &rest[p + 6..];
        let colon = seg.find(':')?;
        let q1 = seg[colon + 1..].find('"')? + colon + 1;
        let q2 = seg[q1 + 1..].find('"')? + q1 + 1;
        Some(seg[q1 + 1..q2].to_string())
    }).unwrap_or_default();
    let mut cols = Vec::new();
    let mut rows = Vec::new();
    if let Some(c) = rest.find('[') {
        let end = find_close(rest, c);
        let coltxt = &rest[c + 1..end - 1];
        for g in split_top_level_groups(coltxt, '[', ']') {
            // split_top_level_groups emits an empty group for each separator
            // comma; phantom columns would shift every positional decode.
            if !g.trim().is_empty() { cols.push(parse_col(&g)); }
        }
        rest = &rest[end..];
    }
    if let Some(r) = rest.find('[') {
        let end = find_close(rest, r);
        let rowtxt = &rest[r + 1..end - 1];
        for g in split_top_level_groups(rowtxt, '[', ']') {
            if !g.trim().is_empty() { rows.push(parse_row(&g, &cols)); }
        }
    }
    Ok(Table { name, cols, rows, ..Default::default() })
}

fn find_close(s: &str, start: usize) -> usize {
    let mut depth = 0;
    let bytes = s.as_bytes();
    for i in start..bytes.len() {
        match bytes[i] {
            b'{' | b'[' | b'(' => depth += 1,
            b'}' | b']' | b')' => { depth -= 1; if depth == 0 { return i + 1; } }
            _ => {}
        }
    }
    s.len()
}

#[cfg(test)]
mod store_tests {
    use super::*;
    #[test]
    fn encode_parse_roundtrip() {
        let db = Db { synonyms: Vec::new(), types: Vec::new(), tables: vec![Arc::new(Table { name: "items".into(),
            cols: vec![Column { name: "id".into(), ty: ColTy::Int, len: 0, ..Default::default() }, Column { name: "label".into(), ty: ColTy::Text, len: 0, ..Default::default() }],
            rows: vec![vec![Value::Int(2), Value::Text("BETA".into())]], ..Default::default() })],
            views: Vec::new(), routines: Vec::new() };
        let enc = encode_db(&db);
        println!("ENC: {}", enc);
        let parsed = parse_db(&enc).unwrap();
        println!("PARSED tables={}", parsed.tables.len());
        assert_eq!(parsed.tables.len(), 1, "parsed tables: {:?}", parsed.tables);
        assert_eq!(parsed.tables[0].name, "items");
        assert_eq!(parsed.tables[0].rows.len(), 1);
    }
}

impl Store {
    /// Seed the ORACLE_USERS table (SYS/SYSTEM/SCOTT/OE/HR/APPS) on first run.
    pub fn seed_users(&mut self) {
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
            let _ = self.finish_statement();
        }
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
