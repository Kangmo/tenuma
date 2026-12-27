//! Scratch-row CPU probe. Run in a verified trace directory containing
//! load.sql. Each layout borrows the same STOCK values and keeps one row
//! live. Time reset separately from reset, fill and consume combined.
use oracle_rust::{
    sql::{ast::Value, run_sql_with},
    store::Store,
};
use std::{fs, hint::black_box, time::Instant};

const REPEATS: usize = 20_000;
const ROUNDS: usize = 11;
const BITS: usize = u64::BITS as usize;
const SPARSE_STRIDE: usize = 8;

#[repr(C)]
struct Masked<'a, const COLUMNS: usize, const WORDS: usize> {
    validity: [u64; WORDS],
    cells: [&'a Value; COLUMNS],
}

impl<'a, const N: usize, const W: usize> Masked<'a, N, W> {
    fn clear(&mut self) {
        self.validity.fill(0);
    }

    fn write(&mut self, column: usize, cell: &'a Value) {
        self.cells[column] = cell;
        self.validity[column / BITS] |= 1u64 << (column % BITS);
    }

    fn get(&self, column: usize) -> Option<&'a Value> {
        (self.validity[column / BITS] & (1u64 << (column % BITS)) != 0).then(|| self.cells[column])
    }

    fn sum_valid(&self) -> usize {
        let mut sum = 0usize;
        for (word, &bits) in self.validity.iter().enumerate() {
            let mut remaining = bits;
            while remaining != 0 {
                let index = word * BITS + remaining.trailing_zeros() as usize;
                sum = sum.wrapping_add(value(self.cells[index]));
                remaining &= remaining - 1;
            }
        }
        sum
    }
}

fn value(cell: &Value) -> usize {
    match cell {
        Value::Int(n) => *n as usize,
        Value::Text(s) => s.len(),
        Value::Float(n) => n.to_bits() as usize,
        Value::Bool(b) => *b as usize,
        Value::Null => panic!("NULL must be represented by the validity flag"),
    }
}

fn measure(mut operation: impl FnMut(usize) -> usize) -> (u128, usize) {
    let mut sum = 0usize;
    let start = Instant::now();
    for i in 0..REPEATS {
        sum = sum.wrapping_add(black_box(operation(i)));
    }
    (start.elapsed().as_nanos(), sum)
}

#[derive(Clone, Copy)]
enum Case {
    ClearFields,
    ClearMask,
    Fields,
    DynamicMask,
    DynamicSetBits,
    FixedMask,
}

fn sample<'a, const N: usize, const W: usize>(
    case: Case,
    source: &'a [Vec<Value>],
    active: &[(usize, usize)],
    fields: &mut [Option<&'a Value>; N],
    masked: &mut Masked<'a, N, W>,
    shape: [u64; W],
) -> (u128, usize) {
    match case {
        Case::ClearFields => measure(|_| {
            fields.fill(None);
            black_box(&*fields);
            0
        }),
        Case::ClearMask => measure(|_| {
            masked.clear();
            black_box(&*masked);
            0
        }),
        Case::Fields => measure(|i| {
            let row = &source[i % source.len()];
            fields.fill(None);
            for &(col, slot) in active {
                fields[col] = Some(&row[slot]);
            }
            black_box(&*fields)
                .iter()
                .flatten()
                .map(|v| value(v))
                .fold(0, usize::wrapping_add)
        }),
        Case::DynamicMask | Case::DynamicSetBits => measure(|i| {
            let row = &source[i % source.len()];
            masked.clear();
            for &(col, slot) in active {
                masked.write(col, &row[slot]);
            }
            let view = black_box(&*masked);
            if matches!(case, Case::DynamicSetBits) {
                return view.sum_valid();
            }
            (0..N)
                .filter_map(|c| view.get(c))
                .map(value)
                .fold(0, usize::wrapping_add)
        }),
        Case::FixedMask => measure(|i| {
            let row = &source[i % source.len()];
            masked.validity = shape;
            for &(col, slot) in active {
                masked.cells[col] = &row[slot];
            }
            black_box(&*masked).sum_valid()
        }),
    }
}

fn run<const N: usize, const W: usize>(source: &[Vec<Value>]) {
    assert_eq!(W, N.div_ceil(BITS));
    let mut masked = Masked::<N, W> {
        validity: [0; W],
        cells: [&Value::Null; N],
    };
    let mut fields = [None; N];
    for (density, stride) in [("dense", 1), ("sparse", SPARSE_STRIDE), ("null", 0)] {
        let active: Vec<_> = (0..N)
            .filter(|c| stride != 0 && c % stride == 0)
            .map(|c| (c, c % source[0].len()))
            .collect();
        masked.clear();
        fields.fill(None);
        for &(col, slot) in &active {
            let cell = &source[0][slot];
            fields[col] = Some(cell);
            masked.write(col, cell);
        }
        for (i, v) in fields.iter().enumerate() {
            assert!(match (*v, masked.get(i)) {
                (None, None) => true,
                (Some(a), Some(b)) => std::ptr::eq(a, b),
                _ => false,
            });
        }
        // This control is eligible only if the whole projection shares
        // a proven validity pattern. Dynamic rows must rebuild their mask.
        let shape = masked.validity;
        let mut cases = [
            Case::ClearFields,
            Case::ClearMask,
            Case::Fields,
            Case::DynamicMask,
            Case::DynamicSetBits,
            Case::FixedMask,
        ];
        let mut samples = [[0u128; ROUNDS]; 6];
        for round in 0..ROUNDS {
            let mut expected = None;
            for case in cases {
                let (ns, sum) = sample(case, source, &active, &mut fields, &mut masked, shape);
                if !matches!(case, Case::ClearFields | Case::ClearMask) {
                    assert_eq!(*expected.get_or_insert(sum), sum);
                }
                samples[case as usize][round] = ns;
            }
            cases.reverse();
        }
        let [clear_fields, clear_mask, nullable, dynamic, set_bits, fixed] =
            samples.map(|mut times| {
                times.sort_unstable();
                times[ROUNDS / 2] as f64 / REPEATS as f64
            });
        println!(
            "{N} {density} reset {clear_fields:.2} {clear_mask:.2} roundtrip \
             {nullable:.2} {dynamic:.2} {set_bits:.2} {fixed:.2} bytes {} {}",
            size_of_val(&fields),
            size_of_val(&masked)
        );
    }
}

fn main() {
    let mut store = Store::memory();
    for sql in fs::read_to_string("load.sql").unwrap().lines() {
        let reply = run_sql_with(sql, &mut store);
        assert!(!reply.starts_with("ORA-"), "{reply}");
    }
    let rows = &store.db.table("stock").unwrap().rows;
    assert!(!rows.is_empty() && !rows[0].is_empty());
    assert!(rows
        .iter()
        .all(|row| row.len() == rows[0].len() && row.iter().all(|cell| !cell.is_null())));
    println!("stock {} columns {}", rows.len(), rows[0].len());
    run::<1, 1>(rows);
    run::<8, 1>(rows);
    run::<16, 1>(rows);
    run::<63, 1>(rows);
    run::<64, 1>(rows);
    run::<65, 2>(rows);
    run::<128, 2>(rows);
}
