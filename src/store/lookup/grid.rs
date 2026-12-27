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
        if height == 1 {
            let buckets = Self::primary_buckets(&pairs, low[0], width)?;
            return Some((None, buckets));
        }
        let area = width.checked_mul(height)?;
        if area > rows.len().checked_mul(MAX_SLOTS_PER_ROW)? {
            return None;
        }
        let grid = Self {
            column,
            low,
            span: [width, height],
        };
        let slot = |position: usize| Some(grid.gathered_position(pairs[position]));
        let buckets = if area == rows.len() && (0..area).all(|i| slot(i) == Some(i)) {
            Buckets::Direct {
                first: 0,
                count: area,
                hit: 0,
            }
        } else {
            grid.runs(&pairs, area)
                .or_else(|| Buckets::grouped(0, area, rows.len(), slot))?
        };
        Some((Some(grid), buckets))
    }

    // A constant second key cannot narrow the primary bucket. Keep
    // the one-slot-per-row limit, signed origin and live predicate.
    fn primary_buckets(pairs: &[[i32; 2]], low: i32, width: usize) -> Option<Buckets> {
        if width > pairs.len() {
            return None;
        }
        let first = i64::from(low);
        let slot = |i: usize| distance(pairs[i][0], low);
        if width == pairs.len() && (0..width).all(|i| slot(i) == Some(i)) {
            return Some(Buckets::Direct {
                first,
                count: width,
                hit: 0,
            });
        }
        Buckets::grouped(first, width, pairs.len(), slot)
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
            let slot = self.gathered_position(run[0]);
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

    // Only for pairs from the gather that established this rectangle.
    // Their offsets are nonnegative, and the checked area fits usize.
    // User-supplied probe coordinates must go through position instead.
    fn gathered_position(&self, pair: [i32; 2]) -> usize {
        let x = (i64::from(pair[0]) - i64::from(self.low[0])) as usize;
        let y = (i64::from(pair[1]) - i64::from(self.low[1])) as usize;
        debug_assert!(x < self.span[0] && y < self.span[1]);
        y * self.span[0] + x
    }

    fn position(&self, pair: [i32; 2]) -> Option<usize> {
        #[cfg(test)]
        PROBE_CHECKS.set(PROBE_CHECKS.get() + 1);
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

#[cfg(test)]
thread_local! {
    static PROBE_CHECKS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[test]
fn builds_use_proven_coordinates_but_probes_check_both_axes() {
    use super::{positions, Hits};
    for (low_x, low_y) in [(i32::MIN, i32::MAX - 1), (-1, -1), (i32::MAX - 2, i32::MIN)] {
        for slots in [
            &[0, 1, 2, 3, 4, 5][..],
            &[0, 2, 1, 4, 5, 3],
            &[0, 0, 2, 2, 2, 3, 5, 5],
            &[2, 3, 2, 3, 0, 0, 5, 5],
        ] {
            let rows = slots
                .iter()
                .map(|slot| {
                    vec![
                        Value::Int(i64::from(low_x + slot % 3)),
                        Value::Int(i64::from(low_y + slot / 3)),
                    ]
                })
                .collect::<Vec<_>>();
            PROBE_CHECKS.set(0);
            let (grid, mut buckets) = Grid::build(&rows, 0, 1).unwrap();
            let grid = grid.unwrap();
            assert_eq!(PROBE_CHECKS.get(), 0, "revalidated during build {slots:?}");
            for y in -1..=2 {
                for x in -1..=3 {
                    let offset = grid.offset(
                        (f64::from(low_x) + f64::from(x)).to_bits(),
                        (f64::from(low_y) + f64::from(y)).to_bits(),
                    );
                    if !(0..3).contains(&x) || !(0..2).contains(&y) {
                        assert_eq!(offset, None, "x={x}, y={y}");
                        continue;
                    }
                    let expected = slots
                        .iter()
                        .enumerate()
                        .filter_map(|(i, slot)| (*slot == 3 * y + x).then_some(i))
                        .collect::<Vec<_>>();
                    let hit = buckets
                        .get_offset(offset.unwrap())
                        .unwrap_or(Hits::Slice(&[]));
                    assert_eq!(positions(0, Some(hit)).collect::<Vec<_>>(), expected);
                }
            }
            assert!(PROBE_CHECKS.get() >= 6);
        }
    }
}
