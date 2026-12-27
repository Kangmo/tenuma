//! Bound the final UTF-8 payload while writing it. The input rows and
//! projection scratch are separate from this output budget.
use super::Value;
use std::fmt::{self, Write};

pub(crate) const REPLY_TOO_LARGE: &str = "ORA-04030: SQL reply byte limit exceeded";

pub(crate) struct ReplyText {
    text: String,
    limit: usize,
}

impl ReplyText {
    pub(crate) fn new(limit: Option<usize>) -> Self {
        Self {
            text: String::new(),
            limit: limit.unwrap_or(usize::MAX),
        }
    }

    pub(crate) fn finish(self) -> String {
        self.text
    }

    pub(super) fn header(&mut self, cols: &[String], count: usize) -> fmt::Result {
        // Reserve a typical numeric field, capped for large or sparse output.
        const FIELD_BYTES: usize = 24;
        const MAX_RESERVE: usize = 64 * 1024;
        let cells = count.saturating_mul(cols.len());
        let header = if count == 0 {
            0
        } else {
            cols.iter().fold(0usize, |n, col| {
                n.saturating_add(col.len()).saturating_add(" | ".len())
            })
        };
        let reserve = cells
            .saturating_mul(FIELD_BYTES)
            .saturating_add(header)
            .min(MAX_RESERVE);
        let initial = ("0 rows selected.\n".len() + reserve).min(self.limit);
        self.text
            .try_reserve_exact(initial)
            .map_err(|_| fmt::Error)?;
        writeln!(self, "{count} rows selected.")?;
        if count > 0 {
            for (index, name) in cols.iter().enumerate() {
                if index > 0 {
                    self.write_str(" | ")?;
                }
                self.write_str(name)?;
            }
            self.write_char('\n')?;
        }
        Ok(())
    }

    pub(super) fn field(&mut self, index: usize, value: &Value) -> fmt::Result {
        if index > 0 {
            self.write_str(" | ")?;
        }
        value.write_text(self)
    }
}

impl Write for ReplyText {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let len = self.text.len();
        if s.len() > self.limit - len {
            return Err(fmt::Error);
        }
        if s.len() > self.text.capacity() - len {
            // A normal String may double past the configured limit.
            let target = self
                .text
                .capacity()
                .saturating_mul(2)
                .max(len + s.len())
                .min(self.limit);
            self.text
                .try_reserve_exact(target - len)
                .map_err(|_| fmt::Error)?;
        }
        self.text.push_str(s);
        Ok(())
    }
}

pub(crate) fn render(
    limit: Option<usize>,
    write: impl FnOnce(&mut ReplyText) -> fmt::Result,
) -> String {
    let mut text = ReplyText::new(limit);
    match write(&mut text) {
        Ok(()) => text.finish(),
        Err(_) => REPLY_TOO_LARGE.into(),
    }
}

pub(crate) fn format_bounded(cols: &[String], rows: &[Vec<Value>], limit: Option<usize>) -> String {
    render(limit, |out| {
        out.header(cols, rows.len())?;
        for row in rows {
            for (index, value) in row.iter().enumerate() {
                out.field(index, value)?;
            }
            out.write_char('\n')?;
        }
        Ok(())
    })
}

pub fn format_result(cols: &[String], rows: &[Vec<Value>]) -> String {
    format_bounded(cols, rows, None)
}

#[test]
fn oversized_fields_fail_before_copying_or_extending_the_buffer() {
    let mut text = ReplyText::new(Some(12));
    text.write_str("é").unwrap();
    let before = text.text.capacity();
    assert!(text.write_str(&"x".repeat(1024)).is_err());
    assert_eq!(text.text.capacity(), before);
    text.write_str("0123456789").unwrap();
    assert!(text.write_char('x').is_err());
    assert_eq!(text.finish(), "é0123456789");
    let rows = [vec![Value::Text("x".repeat(1024))]];
    assert_eq!(
        format_bounded(&["T".into()], &rows, Some(16)),
        REPLY_TOO_LARGE
    );
}
