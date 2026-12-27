//! Bound the final UTF-8 payload while writing it. The input rows and
//! projection scratch are separate from this output budget.
use super::Value;
use std::fmt::{self, Write};

pub(crate) const REPLY_TOO_LARGE: &str = "ORA-04030: SQL reply byte limit exceeded";

pub(crate) struct ReplyText {
    text: String,
    limit: usize,
    // Visible start of the current statement, after any unused count digits.
    start: usize,
}

impl Default for ReplyText {
    fn default() -> Self {
        Self::new(None)
    }
}

impl ReplyText {
    pub(crate) fn as_str(&self) -> &str {
        &self.text
    }

    pub(crate) fn capacity(&self) -> usize {
        self.text.capacity()
    }

    pub(crate) fn reset(&mut self, limit: Option<usize>, hint: usize) -> fmt::Result {
        self.text.clear();
        self.start = 0;
        self.limit = limit.unwrap_or(usize::MAX);
        self.reserve(hint.min(self.limit))
    }

    fn reserve(&mut self, additional: usize) -> fmt::Result {
        let len = self.text.len();
        if additional > self.limit - len {
            return Err(fmt::Error);
        }
        if additional > self.text.capacity() - len {
            let target = self
                .text
                .capacity()
                .saturating_mul(2)
                .max(len + additional)
                .min(self.limit);
            self.text
                .try_reserve_exact(target - len)
                .map_err(|_| fmt::Error)?;
        }
        Ok(())
    }

    pub(crate) fn new(limit: Option<usize>) -> Self {
        Self {
            text: String::new(),
            start: 0,
            limit: limit.unwrap_or(usize::MAX),
        }
    }

    pub(crate) fn finish(mut self) -> String {
        // A standalone String has no range metadata. Only a count that
        // lost digits during filtering needs to move its visible bytes.
        if self.start != 0 {
            self.text.drain(..self.start);
        }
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
        let initial = "0 rows selected.\n".len() + reserve;
        self.reserve(initial.min(self.limit - self.text.len()))?;
        if self.limit == usize::MAX {
            write_header(&mut self.text, cols, count)
        } else {
            write_header(self, cols, count)
        }
    }

    /// A nonempty scan can emit its candidate count as the widest
    /// possible prefix. Extra digits are provisional until finish_count.
    pub(super) fn stream_header(&mut self, cols: &[String], candidates: usize) -> fmt::Result {
        debug_assert_eq!(self.start, self.text.len());
        if candidates >= 10 {
            self.limit = self.limit.saturating_add(candidates.ilog10() as usize);
        }
        self.header(cols, candidates)
    }

    pub(super) fn finish_count(&mut self, candidates: usize, count: usize) -> fmt::Result {
        debug_assert!(count > 0 && count <= candidates);
        let extra = count.ilog10() as usize;
        if self.limit != usize::MAX {
            self.limit -= extra;
            if self.text.len() > self.limit {
                return Err(fmt::Error);
            }
        }
        if count != candidates {
            let end = self.start + 1 + candidates.ilog10() as usize;
            self.start = end - 1 - extra;
            // Both substrings have equal byte length. Leave the unused
            // leading digits outside the visible range, without moving rows.
            self.text
                .replace_range(self.start..end, itoa::Buffer::new().format(count));
        }
        Ok(())
    }

    pub(crate) fn take_range(&mut self) -> std::ops::Range<usize> {
        let end = self.text.len();
        let start = std::mem::replace(&mut self.start, end);
        start..end
    }

    // Direct machine code emits one field at a time. Choose a concrete
    // writer before formatting any part of the value or its separators.
    pub(super) fn field(&mut self, index: usize, value: &Value, last: bool) -> fmt::Result {
        if self.limit == usize::MAX {
            write_field(&mut self.text, index, value, last)
        } else {
            write_field(self, index, value, last)
        }
    }
}

fn write_header(out: &mut impl Write, cols: &[String], count: usize) -> fmt::Result {
    out.write_str(itoa::Buffer::new().format(count))?;
    out.write_str(" rows selected.\n")?;
    if count > 0 {
        for (index, name) in cols.iter().enumerate() {
            if index > 0 {
                out.write_str(" | ")?;
            }
            out.write_str(name)?;
        }
        out.write_char('\n')?;
    }
    Ok(())
}

fn write_field(out: &mut impl Write, index: usize, value: &Value, last: bool) -> fmt::Result {
    if index > 0 {
        out.write_str(" | ")?;
    }
    value.write_text(out)?;
    if last {
        out.write_char('\n')?;
    }
    Ok(())
}

fn write_rows(out: &mut impl Write, rows: &[Vec<Value>]) -> fmt::Result {
    for row in rows {
        for (index, value) in row.iter().enumerate() {
            write_field(out, index, value, false)?;
        }
        // Also terminate zero-column rows.
        out.write_char('\n')?;
    }
    Ok(())
}

#[cfg(test)]
thread_local! {
    static CHECKED_WRITES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Write for ReplyText {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        #[cfg(test)]
        CHECKED_WRITES.set(CHECKED_WRITES.get() + 1);
        self.reserve(s.len())?;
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
        // Select once for the entire materialized row set. The two
        // monomorphizations share all SQL formatting semantics.
        if limit.is_none() {
            write_rows(&mut out.text, rows)
        } else {
            write_rows(out, rows)
        }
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

#[test]
fn only_bounded_selects_enter_the_budget_writer() {
    use crate::sql::{
        batch::{parse_batch, Batch},
        run_sql_with,
    };
    use crate::store::Store;
    let mut store = Store::memory();
    assert_eq!(
        run_sql_with("create table t(v varchar2(16), n number)", &mut store),
        "Table T created"
    );
    assert_eq!(
        run_sql_with("insert into t values ('서울', 3),('ab',4)", &mut store),
        "2 rows inserted"
    );
    let query = "select v,n from t where n>=3";
    let parsed = parse_batch(&[query], 1).unwrap();
    let expected = "2 rows selected.\nV | N\n서울 | 3.000000000000000\nab | 4.000000000000000\n";
    for limit in (0..=expected.len()).map(Some).chain([None]) {
        store.reply_limit = limit;
        CHECKED_WRITES.set(0);
        let single = run_sql_with(query, &mut store);
        let single_checks = CHECKED_WRITES.replace(0);
        let plan = Batch::prepare_executable(&mut store, &parsed, 1).unwrap();
        let batch = plan.execute();
        let direct_checks = CHECKED_WRITES.replace(0);
        if limit.is_some_and(|max| max < expected.len()) {
            assert_eq!(single, REPLY_TOO_LARGE);
            assert_eq!(batch.unwrap_err(), REPLY_TOO_LARGE);
        } else {
            assert_eq!(single, expected);
            assert_eq!(batch.unwrap(), [expected]);
        }
        assert_eq!(
            (single_checks > 0, direct_checks > 0),
            (limit.is_some(), limit.is_some()),
            "limit={limit:?}, ordinary={single_checks}, direct={direct_checks}"
        );
    }
}

#[test]
fn integer_results_bypass_general_formatting() {
    #[derive(Default)]
    struct Output {
        text: String,
        format_calls: usize,
    }
    impl Write for Output {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            self.text.push_str(text);
            Ok(())
        }

        fn write_fmt(&mut self, args: fmt::Arguments<'_>) -> fmt::Result {
            self.format_calls += 1;
            fmt::write(self, args)
        }
    }

    let mut out = Output::default();
    for count in [0, 1, 10, usize::MAX] {
        out.text.clear();
        write_header(&mut out, &["N".into()], count).unwrap();
        let columns = if count > 0 { "N\n" } else { "" };
        assert_eq!(out.text, format!("{count} rows selected.\n{columns}"));
    }
    let mut numbers = vec![i64::MIN, i64::MAX, 0];
    for exponent in 0..=18 {
        let power = 10i64.pow(exponent);
        for n in [power - 1, power, power + 1] {
            numbers.extend([n, -n]);
        }
    }
    for n in numbers {
        out.text.clear();
        Value::Int(n).write_text(&mut out).unwrap();
        assert_eq!(out.text, n.to_string());
        if n.unsigned_abs() < 1u64 << f64::MANTISSA_DIGITS {
            out.text.clear();
            Value::Float(n as f64).write_text(&mut out).unwrap();
            assert_eq!(out.text, format!("{:.15}", n as f64));
        }
    }
    assert_eq!(out.format_calls, 0);
    for n in [-0.0, 1.25, f64::MAX, f64::INFINITY, f64::NAN] {
        out.text.clear();
        Value::Float(n).write_text(&mut out).unwrap();
        assert_eq!(out.text, format!("{n:.15}"));
    }
    assert_eq!(out.format_calls, 5);
}
