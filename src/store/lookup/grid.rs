//! Dense two-column equality probes. Retain only the bounds and the
//! direct, consecutive or scattered positions. Never retain a second row copy.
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
    /// A failed gather requests the normal primary fallback. A successful
    /// one may already provide primary buckets without a two-key grid.
    pub fn build(
        rows: &[Vec<Value>],
        primary: usize,
        column: usize,
    ) -> Option<(Option<Self>, Buckets)> {
        // The offset directory may consume at most twice the space of
        // the row positions, plus its sentinel. Check before allocating.
        const MAX_SLOTS_PER_ROW: usize = 2;
        let mut low = [i32::MAX; 2];
        let mut high = [i32::MIN; 2];
        let mut pairs = Vec::with_capacity(rows.len());
        for row in rows {
            // Rows have separate allocations. Hint the next primary key
            // while processing this one. Eight rows gave the lowest
            // gather time across both tested CPU sets and workloads.
            #[cfg(target_arch = "x86_64")]
            {
                use std::arch::x86_64::{_mm_prefetch, _MM_HINT_T0};
                const LOOKAHEAD: usize = 8;
                let ahead = pairs.len() + LOOKAHEAD;
                if let Some(cell) = rows.get(ahead).and_then(|next| next.get(primary)) {
                    // SAFETY: x86-64 guarantees SSE. The cell belongs
                    // to the borrowed table for the entire build.
                    unsafe { _mm_prefetch::<_MM_HINT_T0>(std::ptr::from_ref(cell).cast()) }
                }
            }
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
        // A constant second key cannot narrow a primary bucket. Keep the
        // ordinary compact index's one-slot-per-row bound and key origin.
        let primary_only = height == 1;
        let limit = if primary_only {
            rows.len()
        } else {
            rows.len().checked_mul(MAX_SLOTS_PER_ROW)?
        };
        if area > limit {
            return None;
        }
        let grid = Self {
            column,
            low,
            span: [width, height],
        };
        let first = if primary_only { i64::from(low[0]) } else { 0 };
        let slot = |position: usize| grid.position(pairs[position]);
        let buckets = if area == rows.len() && (0..area).all(|i| slot(i) == Some(i)) {
            Buckets::Direct {
                first,
                count: area,
                hit: 0,
            }
        } else if primary_only {
            // Group the already checked coordinates in source order. Run
            // ranges are only valid for two-key probes. The native residual
            // still checks the second key after an update or append.
            Buckets::grouped(first, width, pairs.len(), |i| distance(pairs[i][0], low[0]))?
        } else {
            grid.runs(&pairs, area)
                .or_else(|| Buckets::grouped(0, area, rows.len(), slot))?
        };
        Some(((!primary_only).then_some(grid), buckets))
    }

    fn runs(&self, pairs: &[[i32; 2]], area: usize) -> Option<Buckets> {
        // Try only grids known to have duplicates. The exclusive end of
        // every run fits u32 once the full row count has been checked.
        if pairs.len() <= area {
            return None;
        }
        u32::try_from(pairs.len()).ok()?;
        let mut ranges = vec![0..0; area];
        let mut start = 0;
        let mut distinct = 0;
        for run in pairs.chunk_by(|a, b| a == b) {
            let slot = self.position(run[0])?;
            if !ranges[slot].is_empty() {
                // Split key. Scatter all rows to preserve source order.
                return None;
            }
            let end = start + run.len() as u32;
            ranges[slot] = start..end;
            start = end;
            distinct += 1;
        }
        Some(Buckets::Runs { ranges, distinct })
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
