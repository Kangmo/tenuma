use super::{format_result, Value};

#[test]
fn preserves_exact_result_layout() {
    let cols = vec!["a".into(), "b".into()];
    assert_eq!(format_result(&cols, &[]), "0 rows selected.\n");
    let rows = vec![
        vec![Value::Int(i64::MIN), Value::Text("서울 | 'a'\n".into())],
        vec![Value::Bool(true), Value::Null],
        vec![Value::Float(42.0), Value::Text(String::new())],
        vec![],
    ];
    assert_eq!(
        format_result(&cols, &rows),
        concat!(
            "4 rows selected.\na | b\n",
            "-9223372036854775808 | 서울 | 'a'\n\n",
            "true | NULL\n42.000000000000000 | \n\n"
        )
    );
    assert_eq!(format_result(&[], &[vec![]]), "1 rows selected.\n\n\n");
}

#[test]
fn matches_standard_fixed_precision_at_float_boundaries() {
    let mut floats = vec![
        -0.0,
        0.0,
        1.0,
        -2.0,
        12.75,
        1.0 / 3.0,
        f64::from_bits(1),
        f64::MIN_POSITIVE,
        f64::EPSILON,
        (1_u64 << 53) as f64 - 1.0,
        (1_u64 << 53) as f64,
        i64::MAX as f64,
        i64::MIN as f64,
        f64::MAX,
        f64::MIN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
    ];
    floats.extend((-1024..1024).map(f64::from));
    for n in floats {
        let value = Value::Float(n);
        let expected = format!("{n:.15}");
        assert_eq!(value.to_text(), expected);
        assert_eq!(value.to_string(), expected);
        assert_eq!(
            format_result(&["N".into()], &[vec![value]]),
            format!("1 rows selected.\nN\n{expected}\n")
        );
    }
}
