//! Standalone persistence only. HA uses its own typed binary generations.
//! Keep the top-level name map in creation order and cells as JSON scalars.
use super::{ColTy, Column, Db, Table, TableConstraints, Value};
use serde::de::{Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::value::RawValue;
use std::{fmt, fs, io, path::Path};

const VERSION: u8 = 1;

#[derive(Serialize)]
struct OutputTable<'a> {
    version: u8,
    name: &'a str,
    cols: &'a [Column],
    constraints: &'a TableConstraints,
    rows: Rows<'a>,
}

struct Rows<'a>(&'a [Vec<Value>]);
struct Row<'a>(&'a [Value]);
struct Cell<'a>(&'a Value);

impl Serialize for Rows<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(|row| Row(row)))
    }
}

impl Serialize for Row<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(Cell))
    }
}

impl Serialize for Cell<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0 {
            Value::Null => serializer.serialize_none(),
            Value::Bool(b) => serializer.serialize_bool(*b),
            Value::Int(n) => serializer.serialize_i64(*n),
            Value::Float(n) if n.is_finite() => serializer.serialize_f64(*n),
            Value::Float(_) => Err(serde::ser::Error::custom("nonfinite JSON number")),
            Value::Text(s) => serializer.serialize_str(s),
        }
    }
}

pub(super) fn encode(db: &Db) -> io::Result<String> {
    let mut bytes = Vec::new();
    let tables = db.tables.iter().map(|t| {
        let table = OutputTable {
            version: VERSION,
            name: &t.name,
            cols: &t.cols,
            constraints: &t.constraints,
            rows: Rows(&t.rows),
        };
        (&t.name, table)
    });
    serde_json::Serializer::new(&mut bytes)
        .collect_map(tables)
        .map_err(invalid)?;
    String::from_utf8(bytes).map_err(invalid)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InputTable<'a> {
    version: Option<u8>,
    name: String,
    #[serde(borrow)]
    cols: &'a RawValue,
    constraints: Option<TableConstraints>,
    rows: Vec<Vec<serde_json::Value>>,
}

#[derive(Deserialize)]
struct LegacyColumn(String, u8, usize, #[serde(default)] u8);

impl LegacyColumn {
    fn decode(self) -> Result<Column, String> {
        let Self(name, code, len, flags) = self;
        let ty = match code {
            0 => ColTy::Int,
            1 => ColTy::Float,
            2 => ColTy::Text,
            3 => ColTy::Date,
            _ => return Err(format!("unknown column type {code}")),
        };
        const NOT_NULL: u8 = 1;
        const UNIQUE: u8 = 2;
        const PRIMARY: u8 = 4;
        if flags & !(NOT_NULL | UNIQUE | PRIMARY) != 0 {
            return Err(format!("invalid column flags {flags}"));
        }
        Ok(Column {
            name,
            ty,
            len,
            not_null: flags & NOT_NULL != 0,
            unique: flags & UNIQUE != 0,
            primary_key: flags & PRIMARY != 0,
            ..Default::default()
        })
    }
}

fn decode_cell(cell: serde_json::Value, legacy_float: bool) -> Result<Value, String> {
    use serde_json::Value as Json;
    match cell {
        Json::Null => Ok(Value::Null),
        Json::Bool(b) => Ok(Value::Bool(b)),
        Json::String(s) => Ok(Value::Text(s)),
        Json::Number(n) if legacy_float || n.is_f64() => n
            .as_f64()
            .map(Value::Float)
            .ok_or_else(|| "invalid float".into()),
        Json::Number(n) => n
            .as_i64()
            .map(Value::Int)
            .ok_or_else(|| "integer outside signed 64-bit range".into()),
        _ => Err("expected scalar cell".into()),
    }
}

impl InputTable<'_> {
    fn decode(self) -> Result<Table, String> {
        let legacy = self.version.is_none();
        let (cols, constraints) = match (self.version, self.constraints) {
            (Some(VERSION), Some(keys)) => {
                let cols = serde_json::from_str::<Vec<Column>>(self.cols.get())
                    .map_err(|e| e.to_string())?;
                (cols, keys)
            }
            (None, None) => {
                let old = serde_json::from_str::<Vec<LegacyColumn>>(self.cols.get())
                    .map_err(|e| e.to_string())?;
                let cols = old
                    .into_iter()
                    .map(LegacyColumn::decode)
                    .collect::<Result<_, _>>()?;
                (cols, TableConstraints::default())
            }
            _ => return Err("unsupported version or incomplete table schema".into()),
        };
        let mut rows = Vec::with_capacity(self.rows.len());
        for row in self.rows {
            if row.len() != cols.len() {
                return Err(format!("row width mismatch in {}", self.name));
            }
            let values = row
                .into_iter()
                .zip(&cols)
                .map(|(v, col)| decode_cell(v, legacy && col.ty == ColTy::Float));
            rows.push(values.collect::<Result<_, _>>()?);
        }
        Ok(Table {
            name: self.name,
            cols,
            constraints,
            rows,
        })
    }
}

struct Catalog;

impl<'de> Visitor<'de> for Catalog {
    type Value = Db;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a map of named tables")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Db, M::Error> {
        let mut db = Db::default();
        while let Some((key, record)) = map.next_entry::<String, InputTable>()? {
            if key.is_empty() || key != record.name || db.table(&key).is_some() {
                return Err(M::Error::custom(format!(
                    "invalid or duplicate table {key}"
                )));
            }
            db.add_table(record.decode().map_err(M::Error::custom)?);
        }
        crate::sql::validate_database(&db).map_err(M::Error::custom)?;
        Ok(db)
    }
}

fn invalid(error: impl fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error.to_string())
}

pub(super) fn parse_db(text: &str) -> io::Result<Db> {
    let mut parser = serde_json::Deserializer::from_str(text);
    let db = parser.deserialize_map(Catalog).map_err(invalid)?;
    parser.end().map_err(invalid)?;
    Ok(db)
}

pub(super) fn read(path: &Path) -> io::Result<Option<Db>> {
    let result = match fs::read_to_string(path) {
        Ok(text) => parse_db(&text).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => Err(error),
    };
    result.map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserve_scalar_types_precision_and_catalog_order() {
        let text = r#"{"Z":{"name":"Z","cols":[["A",0,0],["B",1,0],["C",3,10]],"rows":[[9007199254740993,2,"x\ny"]]},"A":{"name":"A","cols":[["V",2,0]],"rows":[[null]]}}"#;
        let mut db = parse_db(text).unwrap();
        assert!(matches!(db.tables[0].rows[0][1], Value::Float(2.0)));
        let rows = &mut db.table_mut("A").unwrap().rows;
        for value in [
            Value::Bool(true),
            Value::Float(-0.0),
            Value::Int(i64::MIN),
            Value::Float(f64::from_bits(1)),
        ] {
            rows.push(vec![value]);
        }
        let reopened = parse_db(&encode(&db).unwrap()).unwrap();
        assert_eq!(reopened.tables[0].name, "Z");
        let original = &reopened.tables[0].rows[0];
        assert!(matches!(original[0], Value::Int(9007199254740993)));
        assert!(matches!(original[2], Value::Text(ref s) if s == "x\ny"));
        let rows = &reopened.tables[1].rows;
        assert!(matches!(rows[0][0], Value::Null));
        assert!(matches!(rows[1][0], Value::Bool(true)));
        assert!(matches!(rows[2][0], Value::Float(n) if n.is_sign_negative()));
        assert!(matches!(rows[3][0], Value::Int(i64::MIN)));
        assert!(matches!(rows[4][0], Value::Float(n) if n.to_bits() == 1));
        db.table_mut("A")
            .unwrap()
            .rows
            .push(vec![Value::Float(f64::NAN)]);
        assert!(encode(&db).is_err());
    }

    #[test]
    fn reject_ambiguous_or_damaged_catalogs() {
        let table = r#""T":{"name":"T","cols":[["V",0,0,7]],"rows":[[5]]}"#;
        let text = format!("{{{table}}}");
        for damaged in [
            format!("{{{table},{table}}}"),
            format!("{text} trailing"),
            text.replacen("\"T\"", "\"U\"", 1),
            text.replace("0,0,7", "4,0,7"),
            text.replace("0,0,7", "0,0,9"),
            text.replace("[5]", "[{}]"),
            text.replace("[5]", "[9223372036854775808]"),
        ] {
            assert!(parse_db(&damaged).is_err(), "{damaged}");
        }
    }
}
