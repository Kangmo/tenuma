use oracle_rust::{sql::ast::Value, store::Store};
use std::fmt::Write;

fn scaled(value: f64) -> String {
    let cents = value * 100.0;
    assert!(
        (cents - cents.round()).abs() < 0.00001,
        "{value} exceeds fixture precision"
    );
    (cents.round() as i64).to_string()
}

fn text(s: &str) -> String {
    assert!(!s.contains(['\t', '\n', '\r']));
    format!("s{s}")
}

pub fn snapshot(store: &Store) -> String {
    let mut result = String::new();
    assert_eq!(store.db.tables.len(), 9);
    for table in &store.db.tables {
        writeln!(
            result,
            "{}\t{}\t{}",
            table.name,
            table.rows.len(),
            table.rows[0].len()
        )
        .unwrap();
        for row in &table.rows {
            for (i, value) in row.iter().enumerate() {
                if i > 0 {
                    result.push('\t');
                }
                result.push_str(&match value {
                    Value::Int(n) => n.checked_mul(100).unwrap().to_string(),
                    Value::Float(n) => scaled(*n),
                    Value::Null => "x".into(),
                    Value::Text(s) => text(s),
                    Value::Bool(_) => panic!("unexpected boolean"),
                });
            }
            result.push('\n');
        }
    }
    result
}

// The five operations only project numbers, dates, names and NULLs.
pub fn read(result: &mut String, output: &str) {
    let count = output
        .split_whitespace()
        .next()
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let rows = output.lines().skip(2);
    assert_eq!(rows.clone().count(), count);
    write!(result, "{count}").unwrap();
    for row in rows {
        for field in row.split(" | ").map(str::trim) {
            result.push('\t');
            result.push_str(&match field {
                "NULL" => "x".into(),
                _ => field
                    .parse::<f64>()
                    .map(scaled)
                    .unwrap_or_else(|_| text(field)),
            });
        }
    }
    result.push('\n');
}
