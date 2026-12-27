//! Version-local equality candidates. All layouts return table order so
//! the same native residual predicate can check every candidate.
use super::{Hits, Value};
use std::collections::HashMap;

#[cfg(test)]
mod tests;

type Map = HashMap<u64, Vec<usize>>;

pub(super) enum Buckets {
    // The exclusive probe borrow keeps this one-element slice stable.
    Direct {
        first: i64,
        count: usize,
        hit: usize,
    },
    // Only a paired grid can use these table-relative bounds.
    Runs {
        ranges: Vec<std::ops::Range<u32>>,
        distinct: usize,
    },
    Grouped {
        first: i64,
        starts: Vec<usize>,
        positions: Vec<usize>,
        distinct: usize,
    },
    Hashed(Map),
}

// Use normalized numeric keys, including signed zero. At the precision
// boundary adjacent integer values can share a key. Keep their hash bucket.
fn integer(key: u64) -> Option<i64> {
    const EXACT_LIMIT: f64 = (1_u64 << f64::MANTISSA_DIGITS) as f64;
    let number = f64::from_bits(key);
    let whole = number as i64;
    (number.abs() < EXACT_LIMIT && whole as f64 == number).then_some(whole)
}

pub(super) fn id(row: &[Value], column: usize) -> Option<i64> {
    let value = row.get(column)?;
    if let Value::Int(n) = value {
        return (!value.is_wide_integer()).then_some(*n);
    }
    integer(value.numeric_key()?)
}

fn extend_map(map: &mut Map, rows: &[Vec<Value>], start: usize, column: usize) -> Option<()> {
    for (offset, row) in rows.iter().enumerate() {
        let value = row.get(column)?;
        if !value.is_null() {
            map.entry(value.numeric_key()?)
                .or_default()
                .push(start + offset);
        }
    }
    Some(())
}

impl Buckets {
    pub(super) fn build(rows: &[Vec<Value>], column: usize) -> Option<Self> {
        if let Some(index) = Self::compact(rows, column) {
            return Some(index);
        }
        Self::hashed(rows, column)
    }

    pub(super) fn hashed(rows: &[Vec<Value>], column: usize) -> Option<Self> {
        let mut map = Map::new();
        extend_map(&mut map, rows, 0, column)?;
        Some(Self::Hashed(map))
    }

    fn compact(rows: &[Vec<Value>], column: usize) -> Option<Self> {
        let first = id(rows.first()?, column)?;
        let (mut low, mut high) = (first, first);
        let mut ordered = true;
        for (position, row) in rows.iter().enumerate().skip(1) {
            let key = id(row, column)?;
            ordered &= key - first == position as i64;
            low = low.min(key);
            high = high.max(key);
            // Differences between two exact keys fit i64. Never size an
            // allocation from a sparse or arbitrarily large key range.
            if high - low >= rows.len() as i64 {
                return None;
            }
        }
        if ordered {
            return Some(Self::Direct {
                first,
                count: rows.len(),
                hit: 0,
            });
        }

        let span = (high - low) as usize + 1;
        Self::grouped(low, span, rows.len(), |i| {
            Some((id(&rows[i], column)? - low) as usize)
        })
    }

    pub(super) fn grouped(
        first: i64,
        span: usize,
        count: usize,
        slot_of: impl Fn(usize) -> Option<usize>,
    ) -> Option<Self> {
        let mut starts = vec![0usize; span.checked_add(1)?];
        let mut distinct = 0;
        for position in 0..count {
            let slot = slot_of(position)?;
            distinct += usize::from(starts[slot] == 0);
            starts[slot] += 1;
        }
        // Prefix sums are exclusive ends. Scatter backwards to leave the
        // starting offsets in place and preserve input order within a key.
        for i in 1..=span {
            starts[i] += starts[i - 1];
        }
        let mut positions = vec![0; count];
        for position in (0..count).rev() {
            let slot = slot_of(position)?;
            starts[slot] -= 1;
            positions[starts[slot]] = position;
        }
        Some(Self::Grouped {
            first,
            starts,
            positions,
            distinct,
        })
    }

    pub(super) fn len(&self) -> usize {
        match self {
            Self::Direct { count, .. } => *count,
            Self::Runs { distinct, .. } | Self::Grouped { distinct, .. } => *distinct,
            Self::Hashed(map) => map.len(),
        }
    }

    pub(super) fn get(&mut self, key: u64) -> Option<&[usize]> {
        let first = match self {
            Self::Direct { first, .. } | Self::Grouped { first, .. } => *first,
            Self::Runs { .. } => return None,
            Self::Hashed(map) => return map.get(&key).map(Vec::as_slice),
        };
        self.slice_at(usize::try_from(integer(key)? - first).ok()?)
    }

    pub(super) fn get_offset(&mut self, slot: usize) -> Option<Hits<'_>> {
        if let Self::Runs { ranges, .. } = self {
            let run = ranges.get(slot)?;
            return (!run.is_empty()).then(|| Hits::Run {
                start: run.start,
                len: run.end - run.start,
            });
        }
        self.slice_at(slot).map(Hits::Slice)
    }

    fn slice_at(&mut self, slot: usize) -> Option<&[usize]> {
        match self {
            Self::Direct { count, hit, .. } => {
                if slot >= *count {
                    return None;
                }
                *hit = slot;
                Some(std::slice::from_ref(hit))
            }
            Self::Grouped {
                starts, positions, ..
            } => {
                let start = *starts.get(slot)?;
                let end = *starts.get(slot + 1)?;
                (start < end).then(|| &positions[start..end])
            }
            Self::Runs { .. } | Self::Hashed(_) => None,
        }
    }

    pub(super) fn append(
        &mut self,
        rows: &[Vec<Value>],
        start: usize,
        column: usize,
    ) -> Option<()> {
        let added = &rows[start..];
        match self {
            Self::Hashed(map) => return extend_map(map, added, start, column),
            Self::Direct { first, count, .. } => {
                if added.iter().enumerate().all(|(offset, row)| {
                    id(row, column).is_some_and(|key| key - *first == (start + offset) as i64)
                }) {
                    *count = rows.len();
                    return Some(());
                }
            }
            Self::Runs { .. } | Self::Grouped { .. } => {}
        }
        // A broken progression or mutable group needs growable buckets.
        // Convert once. Subsequent appends visit only their new rows.
        *self = Self::hashed(rows, column)?;
        Some(())
    }
}
