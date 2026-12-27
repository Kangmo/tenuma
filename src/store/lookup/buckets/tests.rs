use super::*;

fn rows(keys: impl IntoIterator<Item = i64>) -> Vec<Vec<Value>> {
    keys.into_iter().map(|key| vec![Value::Int(key)]).collect()
}

#[test]
fn consecutive_offsets_survive_append_and_fall_back_on_duplicate() {
    let mut input = rows(-32..32);
    input[32][0] = Value::Float(-0.0);
    let mut index = Buckets::build(&input, 0).unwrap();
    assert!(matches!(index, Buckets::Direct { .. }));
    for (id, expected) in [(-32.0, 0), (0.0, 32), (31.0, 63)] {
        assert_eq!(index.get(f64::to_bits(id)), Some(&[expected][..]));
    }
    for id in [-33.0, 32.0, 0.5, -32.5, f64::MAX, f64::NAN] {
        assert!(index.get(id.to_bits()).is_none());
    }
    input.extend(rows(32..36));
    index.append(&input, 64, 0).unwrap();
    assert!(matches!(index, Buckets::Direct { .. }));
    assert_eq!(index.get(35f64.to_bits()), Some(&[67][..]));
    input.extend(rows([36, 35]));
    index.append(&input, 68, 0).unwrap();
    assert!(matches!(index, Buckets::Hashed(_)));
    assert_eq!(index.len(), 69);
    assert_eq!(index.get(35f64.to_bits()), Some(&[67, 69][..]));
    assert_eq!(index.get(36f64.to_bits()), Some(&[68][..]));
}

#[test]
fn grouped_offsets_preserve_order_gaps_and_distinct_count() {
    let mut data = rows([2, -1, 2, 0, -1, 0]);
    let mut index = Buckets::build(&data, 0).unwrap();
    assert!(matches!(index, Buckets::Grouped { .. }));
    assert_eq!(index.len(), 3);
    assert_eq!(index.get((-1f64).to_bits()), Some(&[1, 4][..]));
    assert_eq!(index.get(0), Some(&[3, 5][..]));
    assert_eq!(index.get(2f64.to_bits()), Some(&[0, 2][..]));
    for id in [-2.0_f64, 0.5, 1.0, 3.0, f64::MAX] {
        assert!(index.get(id.to_bits()).is_none());
    }
    data.extend(rows([2, 17]));
    index.append(&data, 6, 0).unwrap();
    assert_eq!(index.get(2f64.to_bits()), Some(&[0, 2, 6][..]));
    assert_eq!(index.len(), 4);
    data.extend(rows([2]));
    index.append(&data, 8, 0).unwrap();
    assert_eq!(index.get(2f64.to_bits()), Some(&[0, 2, 6, 8][..]));
    let shuffled = Buckets::build(&rows([2, 1, 3]), 0).unwrap();
    assert_eq!(shuffled.len(), 3);
}

#[test]
fn unusual_numeric_domains_keep_original_lookup_rules() {
    let large = 1_i64 << f64::MANTISSA_DIGITS;
    let mut input = rows([large - 1, large, large + 1]);
    let mut index = Buckets::build(&input, 0).unwrap();
    assert!(matches!(index, Buckets::Hashed(_)));
    assert_eq!(index.get((large as f64).to_bits()), Some(&[1, 2][..]));
    assert_eq!(index.len(), 2);
    input[1][0] = Value::Null;
    input[2][0] = Value::Float(0.25);
    let mut sparse = Buckets::build(&input, 0).unwrap();
    assert_eq!(sparse.len(), 2);
    assert_eq!(sparse.get(0.25_f64.to_bits()), Some(&[2][..]));
    assert!(Buckets::build(&input, 1).is_none());
    input[1][0] = Value::Text("0".into());
    assert!(Buckets::build(&input, 0).is_none());
    assert!(matches!(
        Buckets::build(&rows([1, 999_999_999]), 0),
        Some(Buckets::Hashed(_))
    ));
}

#[test]
fn all_layouts_agree_with_numeric_ordered_positions() {
    for width in [1, 2, 7, 16, 64, 67, 127, 128] {
        for stride in [1, 3, 11, 64] {
            let data = rows((0..128).map(|i| (i * stride) % width - 17));
            let mut index = Buckets::build(&data, 0).unwrap();
            for id in -18..=112 {
                let key = (id as f64).to_bits();
                let expected: Vec<_> = data
                    .iter()
                    .enumerate()
                    .filter_map(|(pos, row)| (row[0].numeric_key() == Some(key)).then_some(pos))
                    .collect();
                assert_eq!(index.get(key).unwrap_or_default(), expected);
            }
        }
    }
}
