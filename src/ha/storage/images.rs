//! Immutable full table plus at most one cumulative suffix. A suffix
//! never references another suffix, so recovery needs at most two reads
//! on a healthy replica. Each kind of file alternates independently.
use super::{encode, Blob, PendingWrites, Storage};
use crate::sql::ast::{Table, Value};
use bincode::Options;
use serde::{Deserialize, Serialize};
use std::io;
use std::sync::Arc;

const MIN_BASE_BYTES: u64 = 32 * 1024;
const MAX_SUFFIX_DIVISOR: u64 = 4;

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
struct Suffix {
    base_rows: usize,
    blob: Blob,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
pub(super) struct Image {
    base: Blob,
    suffix: Option<Suffix>,
}

impl Image {
    pub(super) fn full(base: Blob) -> Self {
        Self { base, suffix: None }
    }

    pub(super) fn single_blob(&self) -> Option<Blob> {
        self.suffix.is_none().then_some(self.base)
    }

    pub(super) fn load(&self, storage: &Storage, index: usize) -> io::Result<Arc<Table>> {
        let mut table: Table = storage.read_pair(&format!("table-{index}"), self.base)?;
        if let Some(suffix) = self.suffix {
            if table.rows.len() != suffix.base_rows
                || suffix.blob.written <= self.base.written
                || suffix.blob.size > self.base.size / MAX_SUFFIX_DIVISOR
            {
                return Err(io::Error::other("invalid table suffix descriptor"));
            }
            let rows: Vec<Vec<Value>> =
                storage.read_pair(&format!("append-{index}"), suffix.blob)?;
            if rows.is_empty() {
                return Err(io::Error::other("empty table suffix"));
            }
            table.rows.extend(rows);
        }
        Ok(Arc::new(table))
    }

    fn encode_suffix(&self, old: &Table, new: &Table) -> io::Result<Option<(usize, Vec<u8>)>> {
        if self.base.size < MIN_BASE_BYTES || !is_append(old, new)? {
            return Ok(None);
        }
        let start = self.suffix.map_or(old.rows.len(), |s| s.base_rows);
        // bincode checks the bound during its size pass before allocating.
        match bincode::DefaultOptions::new()
            .with_limit(self.base.size / MAX_SUFFIX_DIVISOR)
            .serialize(&new.rows[start..])
        {
            Ok(bytes) => Ok(Some((start, bytes))),
            Err(error) if matches!(*error, bincode::ErrorKind::SizeLimit) => Ok(None),
            Err(error) => Err(io::Error::other(error)),
        }
    }
}

impl Storage {
    pub(super) fn write_table(
        &self,
        pending: &mut PendingWrites,
        index: usize,
        generation: u64,
        prior: Option<(Image, &Arc<Table>)>,
        table: &Arc<Table>,
    ) -> io::Result<Image> {
        if let Some((image, old)) = prior {
            if Arc::ptr_eq(old, table) {
                return Ok(image);
            }
            if let Some((base_rows, bytes)) = image.encode_suffix(old, table)? {
                let slot = image.suffix.is_some_and(|s| !s.blob.slot);
                let blob = self.write_pair(
                    pending,
                    &format!("append-{index}"),
                    slot,
                    generation,
                    &bytes,
                )?;
                return Ok(Image {
                    base: image.base,
                    suffix: Some(Suffix { base_rows, blob }),
                });
            }
        }
        let slot = prior.is_some_and(|(image, _)| !image.base.slot);
        let base = self.write_pair(
            pending,
            &format!("table-{index}"),
            slot,
            generation,
            &encode(table)?,
        )?;
        Ok(Image::full(base))
    }
}

pub(super) fn is_append(old: &Table, new: &Table) -> io::Result<bool> {
    if old.rows.len() >= new.rows.len() || old.name != new.name {
        return Ok(false);
    }
    if encode(&(&old.cols, &old.constraints))? != encode(&(&new.cols, &new.constraints))? {
        return Ok(false);
    }
    Ok(old.rows.iter().zip(&new.rows).all(|(left, right)| {
        left.len() == right.len() && left.iter().zip(right).all(|(a, b)| same_value(a, b))
    }))
}

// SQL equality loses representation details, including the sign of zero.
fn same_value(left: &Value, right: &Value) -> bool {
    use Value::*;
    match (left, right) {
        (Null, Null) => true,
        (Int(a), Int(b)) => a == b,
        (Float(a), Float(b)) => a.to_bits() == b.to_bits(),
        (Text(a), Text(b)) => a == b,
        (Bool(a), Bool(b)) => a == b,
        _ => false,
    }
}
