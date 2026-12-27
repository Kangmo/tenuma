use super::images::is_append;
use crate::sql::ast::{Column, Table, Value::*};

#[test]
fn append_checks_storage_identity_instead_of_sql_equality() {
    let row = vec![
        Null,
        Bool(true),
        Int(1 << 53),
        Float(-0.0),
        Float(f64::from_bits(0x7ff8000000000001)),
        Text("서울".into()),
    ];
    let old = Table {
        name: "T".into(),
        cols: vec![Column::default(); row.len()],
        rows: vec![row.clone()],
        ..Table::default()
    };
    let mut new = old.clone();
    assert!(!is_append(&old, &new).unwrap());
    new.rows.push(row);
    assert!(is_append(&old, &new).unwrap());
    for (index, value) in [
        Int(0),
        Bool(false),
        Int((1 << 53) + 1),
        Float(0.0),
        Float(f64::from_bits(0x7ff8000000000002)),
        Text("서울 ".into()),
    ]
    .into_iter()
    .enumerate()
    {
        let mut changed = new.clone();
        changed.rows[0][index] = value;
        assert!(!is_append(&old, &changed).unwrap());
    }
    let mut shorter = new.clone();
    shorter.rows[0].pop();
    assert!(!is_append(&old, &shorter).unwrap());
    let mut renamed = new.clone();
    renamed.name = "U".into();
    assert!(!is_append(&old, &renamed).unwrap());
    let mut altered = new.clone();
    altered.cols[0].not_null = true;
    assert!(!is_append(&old, &altered).unwrap());
    new.constraints.primary_key.push("ID".into());
    assert!(!is_append(&old, &new).unwrap());
}

// Actual OR01 catalog. cab47a5 created JOBS, inserted two rows, then
// created a UNION ALL view followed by a synonym in separate commits.
#[test]
fn compound_catalog_remains_byte_compatible() {
    let bytes = include_bytes!("../../../tests/fixtures/compound-catalog-v1.bin");
    let catalog: super::Catalog<super::Blob> = super::decode(bytes).unwrap();
    assert_eq!(catalog.generation, 5);
    assert_eq!(catalog.tables.len(), 1);
    let db = &catalog.state.db;
    assert_eq!(db.synonyms, [("SEEN".to_string(), "JOBS".to_string())]);
    assert_eq!(db.views[0].0, "UV");
    assert!(
        matches!(&db.views[0].1, crate::sql::ast::Statement::Compound { op, all: true, .. } if op == "UNION")
    );
    assert_eq!(super::encode(&catalog).unwrap(), bytes);
}
