//! A projection borrows source cells until the selected row is emitted.
//! Typed consumers own their returned rows. Batch replies write directly
//! to the final string, including text columns and COUNT(*).
use super::{pipeline::OrderSource, Table, Value, MAX_COLUMNS};
use crate::mlir::{result_header, write_field};
use std::borrow::Cow;

pub(super) struct Projection<'a> {
    pub table: &'a Table,
    pub slots: [usize; MAX_COLUMNS],
}

impl OrderSource<usize> for Projection<'_> {
    fn field<'a>(&'a self, row: &'a usize, column: usize) -> Cow<'a, Value> {
        let cells = &self.table.rows[*row];
        let value = cells.get(self.slots[column]).unwrap_or(&Value::Null);
        // Unadorned columns have NumType::Float in the numeric JIT.
        // Ordering and projection must see exactly the same conversion.
        match value {
            Value::Int(n) => Cow::Owned(Value::Float(*n as f64)),
            Value::Bool(b) => Cow::Owned(Value::Float(u8::from(*b) as f64)),
            other => Cow::Borrowed(other),
        }
    }
}

pub(super) enum Output<'a> {
    Rows(&'a mut Vec<Vec<Value>>),
    Reply(&'a mut String),
}

impl Output<'_> {
    pub fn start(&mut self, names: &[String], count: usize) {
        match self {
            Self::Rows(rows) => rows.reserve(count),
            Self::Reply(text) => **text = result_header(names, count),
        }
    }

    pub fn begin_row(&mut self, width: usize) {
        if let Self::Rows(rows) = self {
            rows.push(Vec::with_capacity(width));
        }
    }

    pub fn field(&mut self, column: usize, value: Cow<'_, Value>, last: bool) {
        match self {
            Self::Rows(rows) => rows.last_mut().unwrap().push(value.into_owned()),
            Self::Reply(text) => {
                write_field(text, column, &value);
                if last {
                    text.push('\n');
                }
            }
        }
    }

    pub fn count(&mut self, names: &[String], count: i64) {
        self.start(names, 1);
        self.begin_row(1);
        self.field(0, Cow::Owned(Value::Int(count)), true);
    }
}
