//! Dense two-column equality probes. Retain only the bounds and the
//! standard direct or grouped positions. Never retain a second row copy.
use super::{buckets::Buckets, Value};

pub(super) struct Grid {
    pub column: usize,
    low: [i32; 2],
    span: [usize; 2],
}

fn coordinate(value: &Value) -> Option<i32> {
    match value {
        Value::Int(n) => i32::try_from(*n).ok(),
        Value::Float(n) => exact(*n),
        _ => None,
    }
}

fn exact(n: f64) -> Option<i32> {
    let whole = n as i32;
    (whole as f64 == n).then_some(whole)
}

fn distance(value: i32, low: i32) -> Option<usize> {
    usize::try_from(i64::from(value) - i64::from(low)).ok()
}

impl Grid {
    pub fn build(rows: &[Vec<Value>], primary: usize, column: usize) -> Option<(Self, Buckets)> {
        // The offset directory may consume at most twice the space of
        // the row positions, plus its sentinel. Check before allocating.
        const MAX_SLOTS_PER_ROW: usize = 2;
        let mut low = [i32::MAX; 2];
        let mut high = [i32::MIN; 2];
        let mut pairs = Vec::with_capacity(rows.len());
        for row in rows {
            let pair = [
                coordinate(row.get(primary)?)?,
                coordinate(row.get(column)?)?,
            ];
            for axis in 0..2 {
                low[axis] = low[axis].min(pair[axis]);
                high[axis] = high[axis].max(pair[axis]);
            }
            pairs.push(pair);
        }
        let width = distance(high[0], low[0])?.checked_add(1)?;
        let height = distance(high[1], low[1])?.checked_add(1)?;
        let area = width.checked_mul(height)?;
        if height == 1 || area > rows.len().checked_mul(MAX_SLOTS_PER_ROW)? {
            return None;
        }
        let grid = Self {
            column,
            low,
            span: [width, height],
        };
        let slot = |position: usize| grid.position(pairs[position]);
        let buckets = if area == rows.len() && (0..area).all(|i| slot(i) == Some(i)) {
            Buckets::Direct {
                first: 0,
                count: area,
                hit: 0,
            }
        } else {
            Buckets::grouped(0, area, rows.len(), slot)?
        };
        Some((grid, buckets))
    }

    fn position(&self, pair: [i32; 2]) -> Option<usize> {
        let x = distance(pair[0], self.low[0])?;
        let y = distance(pair[1], self.low[1])?;
        if x >= self.span[0] || y >= self.span[1] {
            return None;
        }
        // The entire rectangle was checked at construction.
        Some(y * self.span[0] + x)
    }

    pub fn offset(&self, first: u64, second: u64) -> Option<usize> {
        self.position([
            exact(f64::from_bits(first))?,
            exact(f64::from_bits(second))?,
        ])
    }
}
