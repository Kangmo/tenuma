//! A projection borrows source cells until the selected row is emitted.
//! Typed consumers own their returned rows. Batch replies write directly
//! to the final string, including text columns and COUNT(*).
use super::{pipeline::OrderSource, Table, Value, MAX_COLUMNS};
use crate::mlir::{ReplyText, REPLY_TOO_LARGE};
use crate::sql::plsql::PlException;
use std::borrow::Cow;
use std::fmt;

pub(super) struct Projection<'a> {
    pub table: &'a Table,
    pub slots: &'a [usize; MAX_COLUMNS],
}

impl Projection<'_> {
    pub fn field<'a>(&'a self, row: &'a usize, column: usize) -> Cow<'a, Value> {
        self.table.field(row, self.slots[column])
    }
}

impl OrderSource<usize> for Table {
    fn field<'a>(&'a self, row: &'a usize, column: usize) -> Cow<'a, Value> {
        let cells = &self.rows[*row];
        let value = cells.get(column).unwrap_or(&Value::Null);
        // Unadorned columns have NumType::Float in the numeric JIT.
        // Ordering and projection must see exactly the same conversion.
        match value {
            Value::Int(n) if !value.is_wide_integer() => Cow::Owned(Value::Float(*n as f64)),
            Value::Bool(b) => Cow::Owned(Value::Float(u8::from(*b) as f64)),
            other => Cow::Borrowed(other),
        }
    }
}

pub(super) enum Output<'a> {
    Rows(&'a mut Vec<Vec<Value>>),
    Reply(&'a mut ReplyText),
}

fn too_large(_: fmt::Error) -> PlException {
    PlException::from_ora_message(REPLY_TOO_LARGE)
}

impl Output<'_> {
    pub fn start(&mut self, names: &[String], count: usize) -> Result<(), PlException> {
        match self {
            Self::Rows(rows) => rows.reserve(count),
            Self::Reply(text) => text.header(names, count).map_err(too_large)?,
        }
        Ok(())
    }

    pub fn start_stream(&mut self, names: &[String], candidates: usize) -> Result<(), PlException> {
        if let Self::Reply(text) = self {
            text.stream_header(names, candidates).map_err(too_large)?;
        }
        Ok(())
    }

    pub fn finish_stream(&mut self, candidates: usize, count: usize) -> Result<(), PlException> {
        if let Self::Reply(text) = self {
            text.finish_count(candidates, count).map_err(too_large)?;
        }
        Ok(())
    }

    #[inline]
    pub fn begin_row(&mut self, width: usize) {
        if let Self::Rows(rows) = self {
            rows.push(Vec::with_capacity(width));
        }
    }

    #[inline]
    pub fn field(
        &mut self,
        column: usize,
        value: Cow<'_, Value>,
        last: bool,
    ) -> Result<(), PlException> {
        match self {
            Self::Rows(rows) => rows.last_mut().unwrap().push(value.into_owned()),
            Self::Reply(text) => text.field(column, &value, last).map_err(too_large)?,
        }
        Ok(())
    }

    pub fn count(&mut self, names: &[String], count: i64) -> Result<(), PlException> {
        self.start(names, 1)?;
        self.begin_row(1);
        self.field(0, Cow::Owned(Value::Int(count)), true)
    }
}
