use super::*;
use crate::sql::{ast::Column, lexer::Lexer, parser::Parser};

fn condition(text: &str) -> Expr {
    Parser::new(Lexer::new(text).tokens()).condition()
}

#[test]
fn filter_shapes_keep_slots_arity_and_null_semantics_after_binding() {
    let columns = ["A", "B", "C"].map(|name| Column {
        name: name.into(),
        ..Default::default()
    });
    let schema = RowCtx::new(&columns, &[], &[]);
    let cases = [
        ("a='yes' and b between 1 and 7 and c is null", true),
        ("a='no' and b between 1 and 7 and c is null", false),
        ("a='yes' and b between 5 and 9 and c is null", false),
        ("a<>'yes' and b between 1 and 7 and c is null", false),
        ("a='yes' and b not between 1 and 7 and c is null", false),
        ("a='yes' and b between 1 and 7 and c is not null", false),
        ("b in (3,4) and a='yes'", true),
        ("b in (7,8) and a='yes'", false),
        ("b in (4) and a='yes'", true),
        ("b not in (1,null) and a='yes'", false),
        ("b not in (1,2) and a='yes'", true),
        ("b=b and c is null", true),
        ("b=c and c is null", false),
        ("a is null", false),
        ("c is null", true),
    ];
    let filters: Vec<_> = {
        let expressions = cases.map(|(sql, _)| condition(sql));
        let mut cache = FilterTemplates::default();
        let plans = expressions
            .iter()
            .map(|expr| Filter::bind_with(expr, &schema, false, Some(&mut cache)).unwrap())
            .collect();
        assert_eq!(cache.reused, 4);
        plans
    };
    assert!(Arc::ptr_eq(&filters[0].code, &filters[1].code));
    let values = [Value::Text("yes".into()), Value::Int(4), Value::Null];
    for (filter, (text, expected)) in filters.iter().zip(cases) {
        assert_eq!(filter.matches(&values), expected, "{text}");
    }
}

#[test]
fn omitted_partial_columns_do_not_shift_filter_arguments() {
    let columns = [Column {
        name: "V".into(),
        ..Default::default()
    }];
    let tables = ["T".into()];
    let schema = RowCtx::new(&columns, &[], &tables);
    let expr = condition("u.v in (2,3) and u.v between 7 and 9 and u.v='other' and t.v='ok'");
    let filter = Filter::bind(&expr, &schema, true).unwrap();
    assert_eq!(filter.arguments.len(), 1);
    assert!(filter.matches(&[Value::Text("ok".into())]));
    assert!(!filter.matches(&[Value::Text("other".into())]));
}

#[test]
fn oversized_or_excess_shapes_run_without_being_retained() {
    let columns: Vec<_> = (0..=MAX_SHAPES)
        .map(|i| Column {
            name: format!("C{i}"),
            ..Default::default()
        })
        .collect();
    let schema = RowCtx::new(&columns, &[], &[]);
    let wide = condition(&vec!["c0 is null"; MAX_SYMBOLS + 1].join(" and "));
    let expressions: Vec<_> = columns
        .iter()
        .map(|col| condition(&format!("{} is null", col.name)))
        .collect();
    let mut cache = FilterTemplates::default();
    assert!(Filter::bind_with(&wide, &schema, false, Some(&mut cache))
        .unwrap()
        .matches(&[]));
    assert!(cache.kernels.is_empty());
    for expr in &expressions {
        assert!(Filter::bind_with(expr, &schema, false, Some(&mut cache))
            .unwrap()
            .matches(&[]));
    }
    assert_eq!(cache.kernels.len(), MAX_SHAPES);
    assert_eq!(cache.reused, 0);
}

thread_local! {
    pub(super) static INVOCATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[test]
fn null_guard_rejects_completed_rows_before_comparing_keys() {
    let columns = ["ZONE", "WAREHOUSE", "DONE"].map(|name| Column {
        name: name.into(),
        ..Default::default()
    });
    let schema = RowCtx::new(&columns, &[], &[]);
    let expr = condition("zone=1 and warehouse=2 and done is null");
    let filter = Filter::bind(&expr, &schema, false).unwrap();
    INVOCATIONS.set(0);
    for carrier in 1..=64 {
        assert!(!filter.matches(&[Value::Int(1), Value::Int(2), Value::Int(carrier)]));
    }
    let completed_calls = INVOCATIONS.replace(0);
    assert!(filter.matches(&[Value::Int(1), Value::Int(2), Value::Null]));
    assert_eq!(INVOCATIONS.replace(0), 4); // Three tests and the success callback.
    assert!(!filter.matches(&[Value::Int(1), Value::Int(3), Value::Null]));
    assert!(!filter.matches(&[Value::Int(3), Value::Int(2), Value::Null]));
    assert!(filter.matches(&[Value::Int(1), Value::Int(2)]));
    assert_eq!(completed_calls, 64);
}

#[test]
fn multiple_null_guards_preserve_partial_bindings_and_cached_arguments() {
    let columns = ["ID", "DONE", "ASSIGNED"].map(|name| Column {
        name: name.into(),
        ..Default::default()
    });
    let tables = ["T".into(), "T".into(), "T".into()];
    let schema = RowCtx::new(&columns, &[], &tables);
    let first =
        condition("t.id in (2,3) and t.done is null and u.done is null and t.assigned is null");
    let second =
        condition("t.id in (5,6) and t.done is null and u.done is null and t.assigned is null");
    let mut cache = FilterTemplates::default();
    let a = Filter::bind_with(&first, &schema, true, Some(&mut cache)).unwrap();
    let b = Filter::bind_with(&second, &schema, true, Some(&mut cache)).unwrap();
    assert!(Arc::ptr_eq(&a.code, &b.code));
    let pending = [Value::Int(2), Value::Null, Value::Null];
    assert!(a.matches(&pending));
    assert!(!b.matches(&pending));
    assert!(b.matches(&[Value::Int(5), Value::Null, Value::Null]));
    INVOCATIONS.set(0);
    assert!(!a.matches(&[Value::Int(2), Value::Null, Value::Int(4)]));
    assert_eq!(INVOCATIONS.replace(0), 2);
}
