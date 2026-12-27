//! One native count projection per live group index. Replacing any
//! measure or appending rows discards the whole projection at detach.
use super::{buckets, Table};
use crate::codegen::packed::Filter;

const BINS: usize = 256;
type Counts = Box<[u32; BINS + 1]>;

pub(super) struct Packed {
    pub key: u64,
    pub measure: usize,
    data: Data,
}

enum Data {
    Scan(Vec<f64>),
    Prefix { first: i64, counts: Counts },
}

// Center on the first exact key so building the index needs only one
// pass. Reserve slot zero for the empty prefix, including all-low cuts.
fn prefix(table: &Table, positions: &[usize], measure: usize) -> Option<(i64, Counts)> {
    if positions.len() < 2 * BINS {
        return None;
    }
    let key = |i: usize| buckets::id(&table.rows[i], measure);
    let first = key(positions[0])? - (BINS / 2) as i64;
    let mut counts = Box::new([0u32; BINS + 1]);
    for &i in positions {
        let offset = usize::try_from(key(i)? - first).ok()?;
        *counts.get_mut(offset + 1)? += 1;
    }
    for slot in 1..=BINS {
        counts[slot] += counts[slot - 1];
    }
    Some((first, counts))
}

impl Packed {
    pub fn build(table: &Table, positions: &[usize], filter: &Filter) -> Option<Self> {
        // The existing 1 MiB projection limit also bounds each prefix
        // count to 131,072. Small groups use ordinary point probes.
        const MIN_GROUP: usize = 32;
        const MAX_GROUP: usize = (1024 * 1024) / size_of::<f64>();
        if !(MIN_GROUP..=MAX_GROUP).contains(&positions.len()) {
            return None;
        }
        let measure = filter.measure;
        let data = if let Some((first, counts)) = prefix(table, positions, measure) {
            Data::Prefix { first, counts }
        } else {
            let mut values = Vec::with_capacity(positions.len());
            for &i in positions {
                values.push(f64::from_bits(table.rows[i].get(measure)?.narrow_key()?));
            }
            Data::Scan(values)
        };
        Some(Self {
            key: filter.key,
            measure,
            data,
        })
    }

    pub fn count(&self, filter: &Filter) -> Option<i64> {
        let (count, rows, path) = match &self.data {
            Data::Scan(values) => (filter.count(values)?, values.len(), "scan"),
            Data::Prefix { first, counts } => (
                filter.prefix_count(*first, counts.as_slice())?,
                counts[BINS] as usize,
                "prefix",
            ),
        };
        if crate::sql::native::tracing() {
            eprintln!("sql-native: packed-count rows={rows} path={path}");
        }
        Some(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql::ast::Value;

    #[test]
    fn compact_groups_require_exact_keys_and_bounded_deltas() {
        let mut table = Table::default();
        let positions = (0..2 * BINS).collect::<Vec<_>>();
        table.rows = vec![vec![Value::Int(0)]; positions.len()];
        let last = positions.len() - 1;
        table.rows[1][0] = Value::Int(-128);
        table.rows[last][0] = Value::Float(127.);
        let (first, counts) = prefix(&table, &positions, 0).unwrap();
        assert_eq!(first, -128);
        assert_eq!(counts[0], 0);
        assert_eq!(counts[1], 1);
        assert_eq!(counts[128], 1);
        assert_eq!(counts[129], last as u32);
        assert_eq!(counts[BINS], positions.len() as u32);
        assert!(prefix(&table, &positions[..last], 0).is_none());
        for value in [
            Value::Int(-129),
            Value::Int(128),
            Value::Float(0.5),
            Value::Null,
            Value::Int(1_i64 << 53),
            Value::Float(f64::INFINITY),
        ] {
            table.rows[last][0] = value;
            assert!(prefix(&table, &positions, 0).is_none());
        }
    }
}
