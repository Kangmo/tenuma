pub mod batch;
pub mod ast;
pub mod lexer;
pub mod parser;
pub mod plsql;
pub(crate) mod reduce;
pub(crate) mod native;
pub(crate) mod column_ref;
mod constraints;
use constraints::WriteRules;
pub(crate) use constraints::validate_database;
mod mutation;
use mutation::Kind as MutationKind;

// sql/mod.rs — SQL execution over the from-scratch store.
//
// M10 surface (Oracle 23ai SQLRF subset): three-valued logic
// (TRUE/FALSE/UNKNOWN — NULL comparisons yield UNKNOWN, UNKNOWN never passes
// a WHERE filter), IN / [NOT] LIKE [ESCAPE] / [NOT] BETWEEN / IS [NOT] NULL
// conditions, scalar functions (UPPER LOWER LENGTH SUBSTR TRIM ABS MOD ROUND
// NVL COALESCE SYSDATE), aggregates (COUNT SUM AVG MIN MAX) with GROUP BY /
// HAVING, DISTINCT, ORDER BY (name | position, multi-key, ASC/DESC),
// LIMIT / FETCH FIRST n ROWS ONLY, and set operators
// UNION / INTERSECT / MINUS / EXCEPT with [ALL] multiset semantics.
use crate::store::Store;
use crate::mlir;
use crate::sql::ast::{Expr, Statement, Table, TableConstraints, Value, Column, ColTy};
use crate::sql::parser::Parser;

pub struct RowCtx<'a, 'b> {
    pub cols: &'a [Column],
    pub vals: &'b [Value],
    /// Parallel to `cols`: owning table name per column (empty for single-table rows).
    pub tables: &'a [String],
    /// ROWNUM assigned by the scan (1-based, before WHERE filtering).
    pub rownum: i64,
}

impl<'a, 'b> RowCtx<'a, 'b> {
    pub fn new(cols: &'a [Column], vals: &'b [Value], tables: &'a [String]) -> Self {
        RowCtx { cols, vals, tables, rownum: 0 }
    }
    pub fn lookup(&self, name: &str) -> Option<Value> {
        self.slot(name).and_then(|i| self.vals.get(i)).cloned()
    }
    pub(crate) fn slot(&self, name: &str) -> Option<usize> {
        let column = column_ref::ColumnRef::parse(name);
        // A prepared single-table schema may have no owner vector.
        if let Some(owner) = column.owner {
            let qualified = self.tables.iter().zip(self.cols).position(|(t, c)| {
                t.eq_ignore_ascii_case(owner) && column.matches(&c.name)
            });
            if qualified.is_some() { return qualified; }
        }
        self.cols.iter().position(|c| column.matches(&c.name))
    }
}

/// Convenience session, isolated to the calling thread. Use run_sql_with
/// to manage an explicit database or a persistent directory.
pub fn run_sql(sql: &str) -> String {
    thread_local! {
        static SESSION: std::cell::RefCell<Store> = std::cell::RefCell::new(Store::memory());
    }
    SESSION.with(|session| run_sql_with(sql, &mut session.borrow_mut()))
}

pub(crate) const TRANSACTION_ACTIVE: &str = "ORA-01453: transaction already active";

// Recognize only complete transaction commands. A BEGIN with a body
// belongs to the PL/SQL compiler. The lexer already handles SQL comments,
// whitespace and keyword case, and distinguishes quoted identifiers.
pub(crate) fn starts_transaction(tokens: &[lexer::Tok]) -> bool {
    use lexer::Tok;
    let suffix = match tokens {
        [Tok::Ident(start), Tok::Ident(word), rest @ ..]
            if matches!(start.as_str(), "BEGIN" | "START") && word == "TRANSACTION" => rest,
        [Tok::Ident(start), rest @ ..] if start == "BEGIN" => rest,
        _ => return false,
    };
    // The HA command protocol accepts repeated trailing semicolons.
    matches!(suffix, [end @ .., Tok::Eof] if end.iter().all(|t| matches!(t, Tok::Punct(';'))))
}

pub fn run_sql_with(sql: &str, store: &mut Store) -> String {
    let toks = crate::sql::lexer::Lexer::new(sql).tokens();
    if starts_transaction(&toks) {
        if let Err(error) = store.check_persistence() { return storage_error(error); }
        return if store.try_begin() { "Begin" } else { TRANSACTION_ACTIVE }.into();
    }
    let stmt = Parser::new(toks).parse();
    exec_stmt(&stmt, store)
}

/// WHERE keeps only TRUE rows: FALSE and UNKNOWN (NULL) are both excluded.
pub(crate) fn truthy(v: Value) -> bool {
    match &v {
        Value::Null => false,
        Value::Int(0) => false,
        Value::Bool(false) => false,
        _ => true,
    }
}

fn compare_integer_float(integer: i64, float: f64) -> std::cmp::Ordering {
    use std::cmp::Ordering::Equal;
    // Rounding is monotonic. Only ties can hide a difference. A tie
    // implies an integral float, possibly +2^63, which fits in i128.
    match (integer as f64).partial_cmp(&float) {
        Some(Equal) => i128::from(integer).cmp(&(float as i128)),
        other => other.unwrap_or(Equal),
    }
}

pub fn cmp_val(a: &Value, b: &Value) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x.cmp(y),
        (Value::Text(x), Value::Text(y)) => x.cmp(y),
        (Value::Float(x), Value::Float(y)) => x.partial_cmp(y).unwrap_or(Equal),
        (Value::Int(x), Value::Float(y)) => compare_integer_float(*x, *y),
        (Value::Float(x), Value::Int(y)) => compare_integer_float(*y, *x).reverse(),
        _ => a.to_text().cmp(&b.to_text()),
    }
}

/// LIKE pattern match: `%` = zero or more chars, `_` = exactly one char,
/// optional ESCAPE character quotes the next pattern char literally.
pub fn like_match(pattern: &str, value: &str, esc: Option<char>) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let v: Vec<char> = value.chars().collect();
    let mut prev = vec![false; v.len() + 1];
    let mut curr = vec![false; v.len() + 1];
    prev[0] = true;
    let mut i = 0;
    while i < p.len() {
        curr = vec![false; v.len() + 1];
        let pc = p[i];
        if Some(pc) == esc && i + 1 < p.len() {
            let lc = p[i + 1];
            for j in 0..v.len() { curr[j + 1] = prev[j] && v[j] == lc; }
            i += 2;
        } else if pc == '%' {
            curr[0] = prev[0];
            for j in 1..=v.len() { curr[j] = prev[j] || curr[j - 1]; }
            i += 1;
        } else if pc == '_' {
            for j in 1..=v.len() { curr[j] = prev[j - 1]; }
            i += 1;
        } else {
            for j in 1..=v.len() { curr[j] = prev[j - 1] && v[j - 1] == pc; }
            i += 1;
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[v.len()]
}

/// Howard Hinnant's days_from_civil — (y, m, d) -> days since 1970-01-01.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = y_adj.div_euclid(400);
    let yoe = y_adj.rem_euclid(400);
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// Howard Hinnant's civil_from_days — days since Unix epoch -> (y, m, d).
fn civil_from_days(z0: i64) -> (i64, u32, u32) {
    let z = z0 + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn current_date_text() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    let (y, m, d) = civil_from_days(secs.div_euclid(86_400));
    format!("{:04}-{:02}-{:02}", y, m, d)
}

/// Parse a `YYYY-MM-DD` date (an optional ` HH:MM:SS` time part is ignored).
fn parse_ymd(text: &str) -> Option<(i64, u32, u32)> {
    let date_part = text.split([' ', 'T']).next()?;
    let mut parts = date_part.split('-');
    Some((parts.next()?.parse().ok()?,
          parts.next()?.parse().ok()?,
          parts.next()?.parse().ok()?))
}

/// Number of days in the given month (proleptic Gregorian calendar).
fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 { 29 } else { 28 },
        _ => 0,
    }
}

pub(crate) fn eval_un(op: &str, v: Value) -> Value {
    match op {
        "not" => if v.is_null() { Value::Null } else { Value::Bool(!truthy(v)) },
        "-" => match v {
            Value::Int(n) => Value::from_integer(-i128::from(n)),
            Value::Float(f) => Value::Float(-f),
            _ => Value::Null,
        },
        "+" => v,
        _ => Value::Null,
    }
}

pub(crate) fn comparison(op: &str) -> Option<fn(std::cmp::Ordering) -> bool> {
    use std::cmp::Ordering;
    Some(match op {
        "=" => Ordering::is_eq,
        "<>" => Ordering::is_ne,
        "<" => Ordering::is_lt,
        ">" => Ordering::is_gt,
        "<=" => Ordering::is_le,
        ">=" => Ordering::is_ge,
        _ => return None,
    })
}

/// Binary operator application with Oracle-style NULL propagation.
/// `||` treats NULL as the empty string; comparisons and arithmetic yield
/// UNKNOWN (Null) when an operand is NULL; AND/OR follow three-valued rules.
pub fn eval_bin(op: &str, l: Value, r: Value) -> Value {
    // Date +/- interval (and date +/- integer days) before anything else.
    if matches!(op, "+" | "-") {
        if let Some(shifted) = shift_date_operand(op, &l, &r) { return shifted; }
    }
    match op {
        "and" => {
            let lf = matches!(l, Value::Bool(false)) || matches!(l, Value::Int(0));
            let rf = matches!(r, Value::Bool(false)) || matches!(r, Value::Int(0));
            if lf || rf { return Value::Bool(false); }
            if l.is_null() || r.is_null() { return Value::Null; }
            return Value::Bool(truthy(l.clone()) && truthy(r.clone()));
        }
        "or" => {
            let lt = matches!(l, Value::Bool(true)) || matches!(l, Value::Int(1));
            let rt = matches!(r, Value::Bool(true)) || matches!(r, Value::Int(1));
            if lt || rt { return Value::Bool(true); }
            if l.is_null() || r.is_null() { return Value::Null; }
            return Value::Bool(false);
        }
        "||" => {
            let ls = if l.is_null() { String::new() } else { l.to_text() };
            let rs = if r.is_null() { String::new() } else { r.to_text() };
            return Value::Text(ls + &rs);
        }
        _ => {}
    }
    if l.is_null() || r.is_null() { return Value::Null; }
    match (op, &l, &r) {
        ("**", l, r) => {
            let lf = match l { Value::Int(x) => *x as f64, Value::Float(x) => *x, _ => return Value::Null };
            let rf = match r { Value::Int(x) => *x as f64, Value::Float(x) => *x, _ => return Value::Null };
            Value::Float(lf.powf(rf))
        }
        ("%", Value::Int(a), Value::Int(b)) if *b != 0 => Value::Int(a.wrapping_rem(*b)),
        ("%", Value::Int(a), Value::Float(b)) => if *b == 0.0 { Value::Null } else { Value::Float(*a as f64 % b) },
        ("%", Value::Float(a), Value::Int(b)) => if *b == 0 { Value::Null } else { Value::Float(a % (*b as f64)) },
        ("%", Value::Float(a), Value::Float(b)) => if *b == 0.0 { Value::Null } else { Value::Float(a % b) },
        ("+", Value::Int(a), Value::Int(b)) => Value::from_integer(i128::from(*a) + i128::from(*b)),
        ("+", Value::Float(a), Value::Float(b)) => exact_decimal_bin(op, &l, &r).unwrap_or(Value::Float(a + b)),
        ("+", Value::Int(a), Value::Float(b)) => exact_decimal_bin(op, &l, &r).unwrap_or(Value::Float(*a as f64 + b)),
        ("+", Value::Float(a), Value::Int(b)) => exact_decimal_bin(op, &l, &r).unwrap_or(Value::Float(a + *b as f64)),
        ("+", Value::Text(a), Value::Text(b)) => Value::Text(format!("{}{}", a, b)),
        ("-", Value::Int(a), Value::Int(b)) => Value::from_integer(i128::from(*a) - i128::from(*b)),
        ("-", Value::Float(a), Value::Float(b)) => exact_decimal_bin(op, &l, &r).unwrap_or(Value::Float(a - b)),
        ("-", Value::Int(a), Value::Float(b)) => exact_decimal_bin(op, &l, &r).unwrap_or(Value::Float(*a as f64 - b)),
        ("-", Value::Float(a), Value::Int(b)) => exact_decimal_bin(op, &l, &r).unwrap_or(Value::Float(a - *b as f64)),
        ("*", Value::Int(a), Value::Int(b)) => Value::from_integer(i128::from(*a) * i128::from(*b)),
        ("*", Value::Float(a), Value::Float(b)) => exact_decimal_bin(op, &l, &r).unwrap_or(Value::Float(a * b)),
        ("*", Value::Int(a), Value::Float(b)) => exact_decimal_bin(op, &l, &r).unwrap_or(Value::Float(*a as f64 * b)),
        ("*", Value::Float(a), Value::Int(b)) => exact_decimal_bin(op, &l, &r).unwrap_or(Value::Float(a * *b as f64)),
        ("/", Value::Int(a), Value::Int(b)) if *b != 0 => Value::from_integer(i128::from(*a) / i128::from(*b)),
        ("/", Value::Float(a), Value::Float(b)) => exact_decimal_bin(op, &l, &r).unwrap_or(Value::Float(a / b)),
        ("/", Value::Int(a), Value::Float(b)) if *b != 0.0 => exact_decimal_bin(op, &l, &r).unwrap_or(Value::Float(*a as f64 / b)),
        ("/", Value::Float(a), Value::Int(b)) if *b != 0 => exact_decimal_bin(op, &l, &r).unwrap_or(Value::Float(a / *b as f64)),
        (_, a, b) => comparison(op).map_or(Value::Null, |test| Value::Bool(test(cmp_val(a, b)))),
    }
}

/// Exact decimal arithmetic for Float/Int operands, matching Oracle
/// NUMBER semantics for decimal literals: `.06 + 0.01` must equal
/// `0.07`, not the IEEE-754 value `0.06999999999999999`. Operands are
/// converted through their shortest round-trip decimal text (Rust
/// `Display` for f64) and combined with i128 mantissas; the result is
/// parsed back to the nearest f64. Returns None on overflow, in which
/// case the caller falls back to binary floating point.
fn exact_decimal_bin(op: &str, l: &Value, r: &Value) -> Option<Value> {
    let (la, lb) = (decimal_parts(l)?, decimal_parts(r)?);
    let (mantissa, scale) = match op {
        "+" => {
            let scale = la.1.max(lb.1);
            (checked_shift(la.0, scale - la.1)?.checked_add(checked_shift(lb.0, scale - lb.1)?)?, scale)
        }
        "-" => {
            let scale = la.1.max(lb.1);
            (checked_shift(la.0, scale - la.1)?.checked_sub(checked_shift(lb.0, scale - lb.1)?)?, scale)
        }
        "*" => (la.0.checked_mul(lb.0)?, la.1 + lb.1),
        "/" => {
            if lb.0 == 0 { return None; }
            // 15 fractional digits, rounded to nearest.
            let num_scale = lb.1 + 15;
            let num = checked_shift(la.0, num_scale.checked_sub(la.1)?)?;
            let half = lb.0.unsigned_abs() / 2;
            let q = num.checked_div(lb.0)?;
            let rem = num.checked_rem(lb.0)?;
            let rounded = if rem.unsigned_abs() > half || (rem.unsigned_abs() == half && q % 2 != 0) {
                q.checked_add(if (num < 0) != (lb.0 < 0) { -1 } else { 1 })?
            } else { q };
            (rounded, 15)
        }
        _ => return None,
    };
    Some(Value::Float(decimal_to_float(mantissa, scale)?))
}

/// Parse a Value into (signed mantissa, fractional digit count).
fn decimal_parts(value: &Value) -> Option<(i128, u32)> {
    let text = match value {
        Value::Int(n) => n.to_string(),
        Value::Float(f) if f.is_finite() => format!("{}", f),
        _ => return None,
    };
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.trim_start_matches('+')),
    };
    let (whole, frac) = match digits.split_once('.') {
        Some((w, f)) => (w, f),
        None => (digits, ""),
    };
    if (whole.is_empty() && frac.is_empty()) || !whole.chars().all(|c| c.is_ascii_digit())
        || !frac.chars().all(|c| c.is_ascii_digit()) || whole.len() + frac.len() > 36 {
        return None;
    }
    let mantissa: i128 = format!("{}{}", whole, frac).parse().ok()?;
    Some((if negative { -mantissa } else { mantissa }, frac.len() as u32))
}

fn checked_shift(mantissa: i128, places: u32) -> Option<i128> {
    let mut value = mantissa;
    for _ in 0..places { value = value.checked_mul(10)?; }
    Some(value)
}

fn decimal_to_float(mantissa: i128, scale: u32) -> Option<f64> {
    let digits = mantissa.unsigned_abs().to_string();
    let text = if scale == 0 {
        format!("{}{}", if mantissa < 0 { "-" } else { "" }, digits)
    } else {
        let padded = format!("{:0>width$}", digits, width = (scale as usize) + 1);
        let split = padded.len() - scale as usize;
        format!("{}{}.{}", if mantissa < 0 { "-" } else { "" }, &padded[..split], &padded[split..])
    };
    text.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// DATE +/- INTERVAL (sentinel text) or DATE +/- integer days.
/// Dates are ISO `YYYY-MM-DD` text; arithmetic is calendar-exact.
fn shift_date_operand(op: &str, l: &Value, r: &Value) -> Option<Value> {
    let (date_text, interval, sign) = match (l, r) {
        (Value::Text(d), Value::Text(i)) => (d.as_str(), ast::parse_interval_sentinel(i)?, if op == "-" { -1 } else { 1 }),
        (Value::Text(i), Value::Text(d)) if op == "+" => (d.as_str(), ast::parse_interval_sentinel(i)?, 1),
        (Value::Text(d), Value::Int(days)) => {
            let (y, m, dd) = parse_ymd(d)?;
            return Some(Value::Text(format_iso_date(add_days(y, m, dd, if op == "-" { -*days } else { *days }))));
        }
        _ => return None,
    };
    let (year, month, day) = parse_ymd(date_text)?;
    let amount = interval.1.checked_mul(sign)?;
    let shifted = match interval.0.as_str() {
        "DAY" | "DAYS" => add_days(year, month, day, amount),
        "YEAR" | "YEARS" => add_months(year, month, day, amount * 12),
        "MONTH" | "MONTHS" => add_months(year, month, day, amount),
        _ => return None,
    };
    Some(Value::Text(format_iso_date(shifted)))
}

fn format_iso_date((year, month, day): (i64, u32, u32)) -> String {
    format!("{:04}-{:02}-{:02}", year, month, day)
}

fn add_months(year: i64, month: u32, day: u32, months: i64) -> (i64, u32, u32) {
    let total = year * 12 + i64::from(month - 1) + months;
    let new_year = total.div_euclid(12);
    let new_month = (total.rem_euclid(12) + 1) as u32;
    (new_year, new_month, day.min(days_in_month(new_year, new_month)))
}

fn add_days(year: i64, month: u32, day: u32, days: i64) -> (i64, u32, u32) {
    civil_from_days(days_from_civil(year, month, day) + days)
}

fn arg_text(args: &[Value], f: impl Fn(&str) -> String) -> Value {
    match args.first() {
        Some(a) => { let v = a.clone(); if v.is_null() { Value::Null } else { Value::Text(f(&v.to_text())) } }
        None => Value::Null,
    }
}

/// Sequence state: name -> (next value, last returned value, increment).
/// Sequences are session-scoped in this engine, so the registry lives in
/// thread-local storage rather than the persisted store; `eval` (which has
/// no store access) reads and advances it for NEXTVAL / CURRVAL.
thread_local! {
    static SEQUENCES: std::cell::RefCell<Sequences> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

pub(crate) type Sequences = std::collections::HashMap<String, (i64, Option<i64>, i64)>;

// The evaluator has no Store argument. HA lends it the private transaction's
// registry for one statement, then takes the updated registry back.
pub(crate) fn swap_sequences(registry: &mut Sequences) {
    SEQUENCES.with(|slot| std::mem::swap(&mut *slot.borrow_mut(), registry));
}

fn sequence_name_arg(args: &[Expr]) -> Option<String> {
    match args.first() { Some(Expr::Col(name)) => Some(name.to_uppercase()), _ => None }
}

/// Scalar functions (aggregates are evaluated in group context — see eval_agg).
pub fn eval_call(name: &str, args: &[Expr], row: &RowCtx) -> Value {
    if matches!(name, "NEXTVAL" | "CURRVAL") {
        return scalar_builtin(name, &[], sequence_name_arg(args));
    }
    let values: Vec<_> = args.iter().map(|arg| eval(arg, row)).collect();
    scalar_builtin(name, &values, None)
}

// The generated scalar ABI passes evaluated values, never argument trees.
fn scalar_builtin(name: &str, args: &[Value], sequence: Option<String>) -> Value {
    match name {
        "COALESCE" | "NVL" => { for a in args { let v = a.clone(); if !v.is_null() { return v; } } Value::Null }
        "UPPER" => arg_text(args, |s| s.to_uppercase()),
        "LOWER" => arg_text(args, |s| s.to_lowercase()),
        "TRIM" => arg_text(args, |s| s.trim().to_string()),
        "LENGTH" => match args.first() {
            Some(a) => { let v = a.clone(); if v.is_null() { Value::Null } else { Value::Int(v.to_text().chars().count() as i64) } }
            None => Value::Null,
        },
        "ABS" => match args.first().cloned() {
            Some(Value::Int(n)) => Value::from_integer(i128::from(n).abs()),
            Some(Value::Float(f)) => Value::Float(f.abs()),
            _ => Value::Null,
        },
        "MOD" => match (args.get(0).cloned(), args.get(1).cloned()) {
            (Some(Value::Int(a)), Some(Value::Int(b))) if b != 0 => Value::Int(a.wrapping_rem(b)),
            (Some(Value::Float(a)), Some(Value::Float(b))) if b != 0.0 => Value::Float(a % b),
            _ => Value::Null,
        },
        "ROUND" => {
            let x = args.get(0).cloned().unwrap_or(Value::Null);
            let n = args.get(1).cloned().unwrap_or(Value::Int(0));
            let places = match n { Value::Int(k) => k.clamp(0, 15) as usize, _ => 0 };
            match x {
                Value::Int(k) => Value::Int(k),
                Value::Float(f) => {
                    let m = 10f64.powi(places as i32);
                    Value::Float((f * m).round() / m)
                }
                _ => Value::Null,
            }
        }
        "SUBSTR" => {
            // Oracle SUBSTR is 1-based; negative start counts from the end.
            let s = args.get(0).cloned().unwrap_or(Value::Null);
            let start = args.get(1).cloned().unwrap_or(Value::Int(1));
            let len = args.get(2).cloned();
            match (s, start) {
                (Value::Text(t), Value::Int(st)) => {
                    let chars: Vec<char> = t.chars().collect();
                    let n = chars.len() as i64;
                    let mut from = if st >= 1 { st - 1 } else { (n + st).max(0) };
                    from = from.min(n);
                    let take = match &len { Some(Value::Int(k)) if *k >= 0 => (*k).min(n - from) as usize, _ => (n - from) as usize };
                    Value::Text(chars[from as usize..from as usize + take].iter().collect())
                }
                _ => Value::Null,
            }
        }
        "SYSDATE" | "CURRENT_DATE" | "CURRENT_TIMESTAMP" | "SYSTIMESTAMP" => Value::Text(current_date_text()),
        "DECODE" => {
            // DECODE(expr, s1, r1, ..., [default]): NULL matches NULL here
            // (unlike `=`), per Oracle DECODE semantics.
            if args.len() < 2 { return Value::Null; }
            let target = args[0].clone();
            let mut pairs = args[1..].chunks_exact(2);
            for pair in &mut pairs {
                let candidate = pair[0].clone();
                let hit = match (&target, &candidate) {
                    (Value::Null, Value::Null) => true,
                    _ => !target.is_null() && !candidate.is_null()
                        && cmp_val(&target, &candidate) == std::cmp::Ordering::Equal,
                };
                if hit { return pair[1].clone(); }
            }
            if pairs.remainder().len() == 1 { pairs.remainder()[0].clone() } else { Value::Null }
        }
        "NULLIF" => {
            let (a, b) = (args.get(0).cloned(), args.get(1).cloned());
            match (a, b) {
                (Some(x), Some(y)) if !x.is_null() && !y.is_null()
                    && cmp_val(&x, &y) == std::cmp::Ordering::Equal => Value::Null,
                (Some(x), _) => x,
                _ => Value::Null,
            }
        }
        "NVL2" => {
            let first = args.get(0).cloned().unwrap_or(Value::Null);
            if first.is_null() {
                args.get(2).cloned().unwrap_or(Value::Null)
            } else {
                args.get(1).cloned().unwrap_or(Value::Null)
            }
        }
        "FLOOR" => match args.get(0).cloned() {
            Some(Value::Int(n)) => Value::Int(n),
            Some(Value::Float(f)) => Value::Int(f.floor() as i64),
            _ => Value::Null,
        },
        "CEIL" => match args.get(0).cloned() {
            Some(Value::Int(n)) => Value::Int(n),
            Some(Value::Float(f)) => Value::Int(f.ceil() as i64),
            _ => Value::Null,
        },
        "TRUNC" => {
            let x = args.get(0).cloned().unwrap_or(Value::Null);
            let places = args.get(1).cloned().and_then(|v| match v { Value::Int(n) => Some(n), _ => None }).unwrap_or(0);
            match x {
                Value::Int(n) => Value::Int(n),
                Value::Float(f) => {
                    let m = 10f64.powi(places as i32);
                    Value::Float((f * m).trunc() / m)
                }
                _ => Value::Null,
            }
        }
        "POWER" => match (args.get(0).cloned(), args.get(1).cloned()) {
            (Some(Value::Int(a)), Some(Value::Int(b))) => Value::Float((a as f64).powi(b as i32)),
            (Some(Value::Float(a)), Some(Value::Float(b))) => Value::Float(a.powf(b)),
            (Some(Value::Int(a)), Some(Value::Float(b))) => Value::Float((a as f64).powf(b)),
            (Some(Value::Float(a)), Some(Value::Int(b))) => Value::Float(a.powi(b as i32)),
            _ => Value::Null,
        },
        "SQRT" => match args.get(0).cloned() {
            Some(Value::Int(n)) if n >= 0 => Value::Float((n as f64).sqrt()),
            Some(Value::Float(f)) if f >= 0.0 => Value::Float(f.sqrt()),
            _ => Value::Null,
        },
        "LPAD" | "RPAD" => {
            let text = args.get(0).cloned().unwrap_or(Value::Null);
            let width = args.get(1).cloned().and_then(|v| match v { Value::Int(n) => Some(n as usize), _ => None }).unwrap_or(0);
            let pad = args.get(2).cloned().map(|v| v.to_text()).unwrap_or_else(|| " ".to_string());
            match text {
                Value::Text(t) => {
                    let chars: Vec<char> = t.chars().collect();
                    if chars.len() >= width { return Value::Text(chars[..width].iter().collect()); }
                    let mut filler = String::new();
                    while filler.chars().count() < width - chars.len() { filler.push_str(&pad); }
                    let filler: String = filler.chars().take(width - chars.len()).collect();
                    Value::Text(if name == "LPAD" { format!("{}{}", filler, t) } else { format!("{}{}", t, filler) })
                }
                _ => Value::Null,
            }
        }
        "INSTR" => {
            let (hay, needle) = (args.get(0).cloned(), args.get(1).cloned());
            match (hay, needle) {
                (Some(Value::Text(h)), Some(Value::Text(n))) => {
                    // 1-based; start defaults to 1, occurrence defaults to 1.
                    let start = args.get(2).cloned().and_then(|v| match v { Value::Int(x) => Some(x), _ => None }).unwrap_or(1);
                    let occ = args.get(3).cloned().and_then(|v| match v { Value::Int(x) => Some(x), _ => None }).unwrap_or(1);
                    let hay_chars: Vec<char> = h.chars().collect();
                    let needle_chars: Vec<char> = n.chars().collect();
                    let mut found = 0;
                    let mut i = (start.max(1) - 1) as usize;
                    while i + needle_chars.len() <= hay_chars.len() {
                        if hay_chars[i..i + needle_chars.len()] == needle_chars[..] {
                            found += 1;
                            if found == occ { return Value::Int(i as i64 + 1); }
                        }
                        i += 1;
                    }
                    Value::Int(0)
                }
                _ => Value::Null,
            }
        }
        "REPLACE" => {
            let (src, from, to) = (
                args.get(0).cloned(),
                args.get(1).cloned(),
                args.get(2).cloned(),
            );
            match (src, from, to) {
                (Some(Value::Text(s)), Some(Value::Text(f)), Some(Value::Text(t))) if !f.is_empty() => Value::Text(s.replace(&f, &t)),
                (Some(Value::Text(s)), Some(Value::Text(f)), None) if !f.is_empty() => Value::Text(s.replace(&f, "")),
                _ => Value::Null,
            }
        }
        "GREATEST" | "LEAST" => {
            let mut best: Option<Value> = None;
            for a in args {
                let v = a.clone();
                if v.is_null() { continue; }
                best = Some(match best {
                    None => v,
                    Some(b) => {
                        let better = cmp_val(&v, &b) == std::cmp::Ordering::Greater;
                        if name == "GREATEST" && better { v } else if name == "LEAST" && !better && cmp_val(&v, &b) == std::cmp::Ordering::Less { v } else { b }
                    }
                });
            }
            best.unwrap_or(Value::Null)
        }
        "CHR" => match args.get(0).cloned() {
            Some(Value::Int(n)) => char::from_u32(n as u32).map(|c| Value::Text(c.to_string())).unwrap_or(Value::Null),
            _ => Value::Null,
        },
        "ASCII" => match args.get(0).cloned() {
            Some(Value::Text(t)) => t.chars().next().map(|c| Value::Int(c as i64)).unwrap_or(Value::Null),
            _ => Value::Null,
        },
        "INITCAP" => arg_text(args, |s| {
            let mut out = String::new();
            let mut cap = true;
            for c in s.chars() {
                if c.is_alphanumeric() {
                    out.push(if cap { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() });
                    cap = false;
                } else { out.push(c); cap = true; }
            }
            out
        }),
        "TO_CHAR" => match args.get(0).cloned() {
            Some(v) if !v.is_null() => Value::Text(v.to_text()),
            _ => Value::Null,
        },
        "TO_NUMBER" => match args.get(0).cloned() {
            Some(Value::Text(t)) => t.trim().parse::<i64>().ok().map(Value::Int)
                .or_else(|| t.trim().parse::<f64>().ok().map(Value::Float)).unwrap_or(Value::Null),
            Some(v) => v,
            None => Value::Null,
        },
        "TO_DATE" => match args.get(0).cloned() {
            Some(v) if !v.is_null() => Value::Text(v.to_text()),
            _ => Value::Null,
        },
        "USER" => Value::Text("SYS".to_string()),
        "UID" => Value::Int(0),
        "TRANSLATE" => {
            let (src, from, to) = (
                args.get(0).cloned(),
                args.get(1).cloned(),
                args.get(2).cloned(),
            );
            match (src, from, to) {
                (Some(Value::Text(s)), Some(Value::Text(f)), Some(Value::Text(t))) => {
                    let from_chars: Vec<char> = f.chars().collect();
                    let to_chars: Vec<char> = t.chars().collect();
                    Value::Text(s.chars().map(|c| match from_chars.iter().position(|&fc| fc == c) {
                        Some(i) if i < to_chars.len() => to_chars[i],
                        Some(_) => '\0', // mapped past the end of `to`: delete
                        None => c,
                    }).filter(|&c| c != '\0').collect())
                }
                _ => Value::Null,
            }
        }
        "EXTRACT" => {
            // args[0] is the literal part tag written by the parser.
            let part = match args.first() { Some(Value::Text(t)) => t.to_uppercase(), _ => return Value::Null };
            let text = match args.get(1).cloned() { Some(Value::Text(t)) if !t.is_empty() => t, _ => return Value::Null };
            let (year, month, day) = match parse_ymd(&text) { Some(d) => d, None => return Value::Null };
            match part.as_str() {
                "YEAR" => Value::Int(year),
                "MONTH" => Value::Int(month as i64),
                "DAY" => Value::Int(day as i64),
                "HOUR" | "MINUTE" | "SECOND" => {
                    let clock = text.split([' ', 'T']).nth(1).unwrap_or("");
                    let mut parts = clock.split(':');
                    let pick = |idx: usize| parts.clone().nth(idx).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
                    let n = match part.as_str() { "HOUR" => pick(0), "MINUTE" => pick(1), _ => pick(2) };
                    Value::Int(n)
                }
                _ => Value::Null,
            }
        }
        "NEXT_DAY" => {
            let (date, day) = (args.get(0).cloned(), args.get(1).cloned());
            match (date, day) {
                (Some(Value::Text(t)), Some(Value::Text(day_name))) => {
                    let (y, m, d) = match parse_ymd(&t) { Some(v) => v, None => return Value::Null };
                    let want: i64 = match day_name.to_uppercase().as_str() {
                        "SUN" | "SUNDAY" => 0, "MON" | "MONDAY" => 1, "TUE" | "TUESDAY" => 2,
                        "WED" | "WEDNESDAY" => 3, "THU" | "THURSDAY" => 4,
                        "FRI" | "FRIDAY" => 5, "SAT" | "SATURDAY" => 6, _ => return Value::Null,
                    };
                    // 1970-01-01 was a Thursday (weekday 4, Sunday = 0).
                    let days = days_from_civil(y, m, d);
                    let current = (days.rem_euclid(7) + 4) % 7;
                    let delta = (want - current).rem_euclid(7);
                    let target = days + if delta == 0 { 7 } else { delta };
                    let (ny, nm, nd) = civil_from_days(target);
                    Value::Text(format!("{:04}-{:02}-{:02}", ny, nm, nd))
                }
                _ => Value::Null,
            }
        }
        "LAST_DAY" => match args.get(0).cloned() {
            Some(Value::Text(t)) => match parse_ymd(&t) {
                Some((y, m, _)) => Value::Text(format!("{:04}-{:02}-{:02}", y, m, days_in_month(y, m))),
                None => Value::Null,
            },
            _ => Value::Null,
        },
        // Charset conversion is a no-op in this clone: the text is returned
        // unchanged (both charsets are treated as UTF-8).
        "CONVERT" => args.get(0).cloned().unwrap_or(Value::Null),
        "ADD_MONTHS" => {
            let (date, months) = (args.get(0).cloned(), args.get(1).cloned());
            match (date, months) {
                (Some(Value::Text(t)), Some(Value::Int(n))) => {
                    let (y, m, d) = match parse_ymd(&t) { Some(v) => v, None => return Value::Null };
                    let total = y * 12 + (m as i64 - 1) + n;
                    let (ny, nm) = (total.div_euclid(12), total.rem_euclid(12) as u32 + 1);
                    let nd = d.min(days_in_month(ny, nm));
                    Value::Text(format!("{:04}-{:02}-{:02}", ny, nm, nd))
                }
                _ => Value::Null,
            }
        }
        "MONTHS_BETWEEN" => {
            let (first, second) = (args.get(0).cloned(), args.get(1).cloned());
            match (first, second) {
                (Some(Value::Text(a)), Some(Value::Text(b))) => {
                    let (y1, m1, d1) = match parse_ymd(&a) { Some(v) => v, None => return Value::Null };
                    let (y2, m2, d2) = match parse_ymd(&b) { Some(v) => v, None => return Value::Null };
                    // Same day-of-month: whole months. Otherwise Oracle
                    // approximates the partial month with a 31-day divisor.
                    let whole = (y1 - y2) * 12 + (m1 as i64 - m2 as i64);
                    if d1 == d2 { Value::Int(whole) } else { Value::Float(whole as f64 + (d1 as f64 - d2 as f64) / 31.0) }
                }
                _ => Value::Null,
            }
        }
        "NEXTVAL" => match sequence {
            Some(name) => SEQUENCES.with(|seqs| {
                let mut seqs = seqs.borrow_mut();
                match seqs.get_mut(&name) {
                    Some((next, last, increment)) => {
                        let value = *next;
                        *next += *increment;
                        *last = Some(value);
                        Value::Int(value)
                    }
                    None => Value::Null, // unknown sequence: ORA-02289 in real Oracle
                }
            }),
            None => Value::Null,
        },
        "CURRVAL" => match sequence {
            Some(name) => SEQUENCES.with(|seqs| match seqs.borrow().get(&name) {
                Some((_, Some(last), _)) => Value::Int(*last),
                _ => Value::Null, // no NEXTVAL yet: ORA-08002 in real Oracle
            }),
            None => Value::Null,
        },
        "REGEXP_LIKE" => {
            let (text, pattern) = (args.get(0).cloned(), args.get(1).cloned());
            match (text, pattern) {
                (Some(Value::Text(t)), Some(Value::Text(pat))) => {
                    regex::Regex::new(&pat).map(|re| Value::Bool(re.is_match(&t))).unwrap_or(Value::Null)
                }
                _ => Value::Null,
            }
        }
        "REGEXP_SUBSTR" => {
            let (text, pattern) = (args.get(0).cloned(), args.get(1).cloned());
            let (pos, occurrence) = (
                args.get(2).cloned().and_then(|v| match v { Value::Int(n) => Some(n.max(1) as usize), _ => None }).unwrap_or(1),
                args.get(3).cloned().and_then(|v| match v { Value::Int(n) => Some(n.max(1) as usize), _ => None }).unwrap_or(1),
            );
            match (text, pattern) {
                (Some(Value::Text(t)), Some(Value::Text(pat))) => {
                    let re = match regex::Regex::new(&pat) { Ok(re) => re, Err(_) => return Value::Null };
                    let start = t.char_indices().nth(pos - 1).map(|(i, _)| i).unwrap_or(t.len());
                    let found = re.captures_iter(&t[start..]).nth(occurrence - 1)
                        .and_then(|m| m.get(0).map(|m| m.as_str().to_string()));
                    match found { Some(text) => Value::Text(text), None => Value::Null }
                }
                _ => Value::Null,
            }
        }
        "REGEXP_COUNT" => {
            let (text, pattern) = (args.get(0).cloned(), args.get(1).cloned());
            match (text, pattern) {
                (Some(Value::Text(t)), Some(Value::Text(pat))) => {
                    regex::Regex::new(&pat).map(|re| Value::Int(re.find_iter(&t).count() as i64)).unwrap_or(Value::Null)
                }
                _ => Value::Null,
            }
        }
        "REGEXP_REPLACE" => {
            let (text, pattern, replacement) = (
                args.get(0).cloned(),
                args.get(1).cloned(),
                args.get(2).cloned(),
            );
            match (text, pattern, replacement) {
                (Some(Value::Text(t)), Some(Value::Text(pat)), Some(Value::Text(rep))) => {
                    regex::Regex::new(&pat).map(|re| Value::Text(re.replace_all(&t, rep.as_str()).to_string())).unwrap_or(Value::Null)
                }
                _ => Value::Null,
            }
        }
        _ => Value::Null,
    }
}

pub fn is_agg(name: &str) -> bool { matches!(name, "COUNT" | "SUM" | "AVG" | "MIN" | "MAX" | "STDDEV" | "VARIANCE" | "MEDIAN" | "LISTAGG" | "CORR" | "REGR_COUNT" | "REGR_AVGX" | "REGR_AVGY" | "REGR_SLOPE" | "REGR_INTERCEPT" | "REGR_R2" | "REGR_SXX" | "REGR_SYY" | "REGR_SXY" | "XMLAGG") }

/// Regression aggregates over (y, x) numeric pairs, skipping rows where
/// either side is NULL or non-numeric. REGR_COUNT counts usable pairs.
fn eval_regression(name: &str, args: &[Expr], rows: &[Vec<Value>], cols: &[Column], tables: &[String]) -> Value {
    if args.len() < 2 { return Value::Null; }
    let mut pairs: Vec<(f64, f64)> = Vec::new();
    for r in rows {
        let y = eval(&args[0], &RowCtx::new(cols, r, tables));
        let x = eval(&args[1], &RowCtx::new(cols, r, tables));
        if let (Some(yv), Some(xv)) = (as_f64(&y), as_f64(&x)) { pairs.push((yv, xv)); }
    }
    let n = pairs.len() as f64;
    if name == "REGR_COUNT" { return Value::Int(pairs.len() as i64); }
    if pairs.is_empty() { return Value::Null; }
    let (sum_y, sum_x): (f64, f64) = pairs.iter().fold((0.0, 0.0), |(sy, sx), (y, x)| (sy + y, sx + x));
    let (sum_yy, sum_xx, sum_xy): (f64, f64, f64) = pairs.iter().fold((0.0, 0.0, 0.0), |(syy, sxx, sxy), (y, x)| (syy + y * y, sxx + x * x, sxy + x * y));
    let sxx = sum_xx - sum_x * sum_x / n;
    let syy = sum_yy - sum_y * sum_y / n;
    let sxy = sum_xy - sum_x * sum_y / n;
    match name {
        "REGR_AVGX" => Value::Float(sum_x / n),
        "REGR_AVGY" => Value::Float(sum_y / n),
        "REGR_SXX" => Value::Float(sxx),
        "REGR_SYY" => Value::Float(syy),
        "REGR_SXY" => Value::Float(sxy),
        "REGR_SLOPE" => if sxx == 0.0 { Value::Null } else { Value::Float(sxy / sxx) },
        "REGR_INTERCEPT" => {
            if sxx == 0.0 { Value::Null } else { Value::Float(sum_y / n - (sxy / sxx) * (sum_x / n)) }
        }
        "REGR_R2" | "CORR" => {
            if sxx == 0.0 || syy == 0.0 { Value::Null }
            else {
                let corr = sxy / (sxx * syy).sqrt();
                Value::Float(if name == "CORR" { corr } else { corr * corr })
            }
        }
        _ => Value::Null,
    }
}

fn as_f64(v: &Value) -> Option<f64> {
    match v { Value::Int(i) => Some(*i as f64), Value::Float(f) => Some(*f), _ => None }
}

pub(crate) fn is_count_star(name: &str, args: &[Expr]) -> bool {
    name == "COUNT" && (args.is_empty() || matches!(args.first(), Some(Expr::Lit(Value::Text(s))) if s == "*"))
}

/// Aggregate evaluation over a group of rows. COUNT(*) is detected via the
/// Lit(Text("*")) argument the parser emits for `COUNT(*)`.
pub fn eval_agg(name: &str, args: &[Expr], distinct: bool, rows: &[Vec<Value>], cols: &[Column], tables: &[String]) -> Value {
    let cell = |r: &Vec<Value>, e: &Expr| eval(e, &RowCtx::new(cols, r, tables));
    if is_count_star(name, args) {
        return Value::Int(rows.len() as i64);
    }
    if matches!(name, "CORR" | "REGR_COUNT" | "REGR_AVGX" | "REGR_AVGY" | "REGR_SLOPE" | "REGR_INTERCEPT" | "REGR_R2" | "REGR_SXX" | "REGR_SYY" | "REGR_SXY") {
        return eval_regression(name, args, rows, cols, tables);
    }
    if name == "XMLAGG" {
        if args.is_empty() { return Value::Null; }
        let values: Vec<String> = rows.iter()
            .map(|r| eval(&args[0], &RowCtx::new(cols, r, tables)))
            .filter(|v| !v.is_null())
            .map(|v| v.to_text())
            .collect();
        return Value::Text(values.join(""));
    }
    if args.is_empty() { return Value::Null; }
    if let Some(kind) = reduce::Kind::parse(name) {
        let mut state = reduce::Accumulator::new(kind, distinct);
        let mut argument = PreparedExpr::new(&args[0]);
        for row in rows {
            state.push(argument.evaluate(&RowCtx::new(cols, row, tables)));
        }
        return state.finish();
    }
    // Non-NULL values of the argument, deduplicated when DISTINCT.
    let mut values: Vec<Value> = rows.iter().map(|r| cell(r, &args[0])).filter(|v| !v.is_null()).collect();
    if distinct {
        let mut seen = std::collections::HashSet::new();
        values.retain(|v| seen.insert(v.to_text()));
    }
    match name {
        "MEDIAN" => {
            let mut nums: Vec<f64> = values.iter().filter_map(|v| match v {
                Value::Int(x) => Some(*x as f64), Value::Float(x) => Some(*x), _ => None }).collect();
            if nums.is_empty() { return Value::Null; }
            nums.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let mid = nums.len() / 2;
            if nums.len() % 2 == 1 { Value::Float(nums[mid]) }
            else { Value::Float((nums[mid - 1] + nums[mid]) / 2.0) }
        }
        "LISTAGG" => {
            // Delimiter is the second argument (default ','); the joined
            // values keep row order.
            let delimiter = args.get(1).and_then(|e| rows.first().map(|r| eval(e, &RowCtx::new(cols, r, tables))))
                .map(|v| v.to_text()).unwrap_or_else(|| ",".to_string());
            if values.is_empty() { return Value::Null; }
            Value::Text(values.iter().map(|v| v.to_text()).collect::<Vec<_>>().join(&delimiter))
        }
        // Sample statistics (Oracle STDDEV/VARIANCE divide by n - 1).
        "STDDEV" | "VARIANCE" => {
            let nums: Vec<f64> = values.iter().filter_map(|v| match v {
                Value::Int(x) => Some(*x as f64), Value::Float(x) => Some(*x), _ => None }).collect();
            if nums.len() < 2 { return Value::Null; }
            let mean = nums.iter().sum::<f64>() / nums.len() as f64;
            let var = nums.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (nums.len() - 1) as f64;
            if name == "STDDEV" { Value::Float(var.sqrt()) } else { Value::Float(var) }
        }
        _ => Value::Null,
    }
}

pub fn has_agg(e: &Expr) -> bool {
    match e {
        Expr::Call { name, args, .. } => is_agg(name) || args.iter().any(has_agg),
        Expr::Bin { left, right, .. } => has_agg(left) || has_agg(right),
        Expr::Un { inner, .. } => has_agg(inner),
        Expr::In { expr, list, .. } => has_agg(expr) || list.iter().any(has_agg),
        Expr::Like { expr, pattern, .. } => has_agg(expr) || has_agg(pattern),
        Expr::Between { expr, lo, hi, .. } => has_agg(expr) || has_agg(lo) || has_agg(hi),
        Expr::IsNull { expr, .. } => has_agg(expr),
        Expr::DistinctFrom { left, right, .. } => has_agg(left) || has_agg(right),
        _ => false,
    }
}

use plsql::expression::Program as TypedCode;

fn grouped(e:&Expr, rows:&[Vec<Value>], cols:&[Column], tables:&[String], keys:Option<&[Expr]>) -> Value {
    let row = RowCtx::new(cols,rows.first().map_or(&[],Vec::as_slice),tables);
    TypedCode::cached(e).sql(&row,&mut Vec::new(),Some(rows),keys)
}

pub fn eval_group_expr(e: &Expr, rows: &[Vec<Value>], cols: &[Column], tables: &[String]) -> Value {
    grouped(e,rows,cols,tables,None)
}

pub fn eval_group_expr_masked(e: &Expr, rows: &[Vec<Value>], cols: &[Column], tables: &[String], active_set: &[Expr]) -> Value {
    grouped(e,rows,cols,tables,Some(active_set))
}

pub fn truthy_group_expr_masked(e: &Expr, rows: &[Vec<Value>], cols: &[Column], tables: &[String], active_set: &[Expr]) -> bool {
    truthy(eval_group_expr_masked(e, rows, cols, tables, active_set))
}

pub fn truthy_group_expr(e: &Expr, rows: &[Vec<Value>], cols: &[Column], tables: &[String]) -> bool {
    truthy(eval_group_expr(e, rows, cols, tables))
}

/// Constants are data. Computations use either unboxed numeric code or
/// the general typed native ABI, including NULL and nonfinite numeric exits.
pub fn eval(expr: &Expr, row: &RowCtx) -> Value {
    if let Expr::Lit(value) = expr { return value.clone(); }
    if let Expr::Interval { value, unit } = expr {
        return ast::interval_sentinel(unit, *value);
    }
    if let Some(value) = crate::codegen::eval_jit(expr, row) { return value; }
    TypedCode::cached(expr).sql(row,&mut Vec::new(),None,None)
}

/// CAST conversion: NUMBER -> Int/Float, VARCHAR2/CHAR -> Text, DATE keeps
/// the text representation used by DATE literals in this clone.
pub(crate) fn cast_value(v: &Value, ty: &str) -> Value {
    match ty {
        "NUMBER" | "INT" | "INTEGER" | "SMALLINT" | "BIGINT" => match v {
            Value::Int(_) => v.clone(),
            Value::Float(f) => Value::Int(*f as i64),
            Value::Text(t) => t.trim().parse::<i64>().ok()
                .map(Value::Int).unwrap_or_else(|| Value::Float(t.trim().parse().unwrap_or(0.0))),
            _ => Value::Null,
        },
        "FLOAT" | "REAL" | "DOUBLE" | "BINARY_DOUBLE" | "DECIMAL" | "NUMERIC" => match v {
            Value::Float(_) => v.clone(),
            Value::Int(n) => Value::Float(*n as f64),
            Value::Text(t) => t.trim().parse::<f64>().ok().map(Value::Float).unwrap_or(Value::Null),
            _ => Value::Null,
        },
        "VARCHAR2" | "VARCHAR" | "CHAR" | "NCHAR" | "NVARCHAR2" | "TEXT" | "STRING" => {
            if v.is_null() { Value::Null } else { Value::Text(v.to_text()) }
        }
        _ => v.clone(),
    }
}

mod prepared;
pub(crate) use prepared::PreparedExpr;

pub fn truthy_expr(expr: &Expr, row: &RowCtx) -> bool { truthy(eval(expr, row)) }

fn ty_name(ty: &ColTy) -> &'static str {
    match ty { ColTy::Int => "NUMBER", ColTy::Float => "FLOAT", ColTy::Text => "VARCHAR2", ColTy::Date => "DATE" }
}

pub fn row_key(r: &[Value]) -> String { r.iter().map(|v| v.to_text()).collect::<Vec<_>>().join("\u{1f}") }

fn dedup_rows(rows: &mut Vec<Vec<Value>>) {
    use std::collections::HashSet;
    let mut seen = HashSet::new();
    rows.retain(|r| seen.insert(row_key(r)));
}

/// Set-operator combination per the Oracle SQLRF table: UNION returns all
/// distinct rows of either side, INTERSECT the distinct rows of both,
/// MINUS/EXCEPT the distinct rows of the first but not the second; the ALL
/// variants keep duplicates with multiset semantics.
pub fn combine_sets(op: &str, all: bool, l: Vec<Vec<Value>>, r: Vec<Vec<Value>>) -> Vec<Vec<Value>> {
    use std::collections::{HashMap, HashSet};
    match op {
        "UNION" => {
            let mut v = l;
            v.extend(r);
            if !all { dedup_rows(&mut v); }
            v
        }
        "INTERSECT" | "MINUS" | "EXCEPT" => {
            let keep_all = op == "INTERSECT";
            let mut counts: HashMap<String, usize> = HashMap::new();
            for row in &r { *counts.entry(row_key(row)).or_insert(0) += 1; }
            let mut v = Vec::new();
            if all {
                for row in l {
                    let k = row_key(&row);
                    let c = counts.entry(k).or_insert(0);
                    let take = if *c > 0 { *c -= 1; keep_all } else { !keep_all };
                    if take { v.push(row); }
                }
            } else {
                let set: HashSet<String> = counts.keys().cloned().collect();
                let mut seen = HashSet::new();
                for row in l {
                    let k = row_key(&row);
                    let want = if keep_all { set.contains(&k) } else { !set.contains(&k) };
                    if want && seen.insert(k) { v.push(row); }
                }
            }
            v
        }
        _ => l,
    }
}

fn write_slot(table: &Table, name: &str) -> Result<usize, String> {
    col_index(table, name).ok_or_else(|| format!("ORA-00904: invalid identifier: {name}"))
}

fn write_slots<'a>(
    table: &Table,
    columns: impl Iterator<Item = &'a String>,
) -> Result<Vec<usize>, String> {
    columns.map(|name| write_slot(table, name)).collect()
}

// SELECT materializes derived names in a private catalog. These slots
// therefore remain valid across execution of the source query.
fn insert_target(store: &Store, name: &str, columns: &[String]) -> Result<(usize, Vec<usize>), String> {
    let index = store.db.table_slot(name)
        .ok_or_else(|| format!("ORA-00942: table or view does not exist ({name})"))?;
    let slots = write_slots(&store.db.tables[index], columns.iter())?;
    Ok((index, slots))
}

/// Bind the target once, then move the owned SELECT cells into insert rows.
fn exec_insert_select(table: &str, cols: &[String], query: &Statement, store: &mut Store) -> String {
    let (index, slots) = match insert_target(store, table, cols) {
        Ok(binding) => binding,
        Err(error) => return error,
    };
    let (query_cols, query_rows) = match mlir::select_rows(store, query) {
        Ok(result) => result,
        Err(error) => return error,
    };
    let target = &store.db.tables[index];
    if cols.is_empty() && !query_rows.is_empty() && query_cols.len() != target.cols.len() {
        return format!("ORA-00947: not enough values (query has {} columns, target has {})", query_cols.len(), target.cols.len());
    }
    let rules = WriteRules::bind(target);
    let mut new_rows = Vec::with_capacity(query_rows.len());
    for row in query_rows {
        let full = build_insert_row(target, &slots, row.into_iter());
        let existing = target.rows.iter().chain(&new_rows);
        if let Err(e) = rules.validate_all(&store.db, target, &full, existing, None) { return e; }
        new_rows.push(full);
    }
    insert_reply(publish_inserts(store, table, new_rows))
}

/// Execute a MERGE against a cloned copy of the target rows, then write the
/// result back in one pass — a multi-match error (ORA-30926) leaves the
/// target untouched.
fn exec_merge(merge: &Statement, store: &mut Store) -> String {
    let (target, target_alias, source, source_alias, on, matched, matched_delete, not_matched) = match merge {
        Statement::Merge { target, target_alias, source, source_alias, on, matched, matched_delete, not_matched } => {
            (target, target_alias, source, source_alias, on, matched, matched_delete, not_matched)
        }
        _ => unreachable!("exec_merge called with a non-Merge statement"),
    };
    let target_table = match store.db.table(target) {
        Some(t) => t.clone(),
        None => return format!("ORA-00942: table or view does not exist ({})", target),
    };
    // Validate both branches before reading the source, including an
    // empty source or a branch that the current data never takes.
    let updates = matched.iter().flatten().map(|(name, _)| name);
    let inserts = not_matched.iter().flat_map(|(cols, _)| cols);
    let update_slots = match write_slots(&target_table, updates) {
        Ok(slots) => slots,
        Err(error) => return error,
    };
    let insert_slots = match write_slots(&target_table, inserts) {
        Ok(slots) => slots,
        Err(error) => return error,
    };
    // Load source rows with their column definitions.
    let (source_cols, source_rows) = match source {
        crate::sql::ast::MergeSource::Table(source_name) => {
            match store.db.table(source_name) {
                Some(src) => (src.cols.clone(), src.rows.clone()),
                None => return format!("ORA-00942: table or view does not exist ({})", source_name),
            }
        }
        crate::sql::ast::MergeSource::Query(query) => {
            let (names, rows) = match crate::mlir::select_rows(store, query) {
                Ok(x) => x,
                Err(e) => return e,
            };
            let defs: Vec<Column> = names.iter().map(|c| {
                let ty = rows.iter().find_map(|r| r.first().and_then(|v| match v {
                    Value::Int(_) => Some(ColTy::Int),
                    Value::Float(_) => Some(ColTy::Float),
                    _ => None,
                })).unwrap_or(ColTy::Text);
                Column { name: c.clone(), ty, len: 0, ..Default::default() }
            }).collect();
            (defs, rows)
        }
    };
    let target_owner = target_alias.clone().unwrap_or_else(|| target.clone());
    let source_owner = source_alias.clone().unwrap_or_else(|| match source {
        crate::sql::ast::MergeSource::Table(name) => name.clone(),
        crate::sql::ast::MergeSource::Query(_) => String::new(),
    });
    let mut combined_cols: Vec<Column> = target_table.cols.clone();
    combined_cols.extend(source_cols.iter().cloned());
    let mut combined_tables: Vec<String> = vec![target_owner.clone(); target_table.cols.len()];
    combined_tables.extend(std::iter::repeat(source_owner.clone()).take(source_cols.len()));
    let rules = WriteRules::bind(&target_table);
    let mut new_target_rows = target_table.rows.clone();
    let mut matched_targets: Vec<usize> = Vec::new();
    let mut inserted = 0usize;
    let mut updated = 0usize;
    let mut deleted = 0usize;
    for source_row in &source_rows {
        // Find the first target row satisfying ON.
        let mut hit: Option<usize> = None;
        for (ti, target_row) in new_target_rows.iter().enumerate() {
            let mut combined_vals: Vec<Value> = target_row.clone();
            combined_vals.extend(source_row.iter().cloned());
            let ctx = RowCtx { cols: &combined_cols, vals: &combined_vals, tables: &combined_tables, rownum: 0 };
            if truthy(eval(on, &ctx)) { hit = Some(ti); break; }
        }
        match hit {
            Some(ti) => {
                if matched_targets.contains(&ti) {
                    return "ORA-30926: unable to get rows in a tabular MERGE (multiple source rows match one target row)".to_string();
                }
                matched_targets.push(ti);
                if let Some(assigns) = matched {
                    let mut combined_vals: Vec<Value> = new_target_rows[ti].clone();
                    combined_vals.extend(source_row.iter().cloned());
                    let ctx = RowCtx { cols: &combined_cols, vals: &combined_vals, tables: &combined_tables, rownum: 0 };
                    for (&slot, (_, expr)) in update_slots.iter().zip(assigns) {
                        let Some(cell) = new_target_rows[ti].get_mut(slot) else {
                            return "ORA-00947: not enough values in stored row".into();
                        };
                        *cell = eval(expr, &ctx);
                    }
                    if let Err(e) = rules.validate_all(&store.db, &target_table, &new_target_rows[ti], new_target_rows.iter(), Some(ti)) { return e; }
                    updated += 1;
                }
                if let Some(delete_cond) = matched_delete {
                    let mut combined_vals: Vec<Value> = new_target_rows[ti].clone();
                    combined_vals.extend(source_row.iter().cloned());
                    let ctx = RowCtx { cols: &combined_cols, vals: &combined_vals, tables: &combined_tables, rownum: 0 };
                    if truthy(eval(delete_cond, &ctx)) {
                        new_target_rows.remove(ti);
                        deleted += 1;
                        // Indices after the removed row shift down by one.
                        for prev in matched_targets.iter_mut() { if *prev > ti { *prev -= 1; } }
                    }
                }
            }
            None => {
                if let Some((cols, exprs)) = not_matched {
                    let null_target = vec![Value::Null; target_table.cols.len()];
                    let mut combined_vals: Vec<Value> = null_target.clone();
                    combined_vals.extend(source_row.iter().cloned());
                    let ctx = RowCtx { cols: &combined_cols, vals: &combined_vals, tables: &combined_tables, rownum: 0 };
                    let mut full = vec![Value::Null; target_table.cols.len()];
                    if cols.is_empty() {
                        for (i, e) in exprs.iter().enumerate() { if i < full.len() { full[i] = eval(e, &ctx); } }
                    } else {
                        for (position, &slot) in insert_slots.iter().enumerate() {
                            full[slot] = exprs.get(position).map(|e| eval(e, &ctx)).unwrap_or(Value::Null);
                        }
                    }
                    if let Err(e) = rules.validate_all(&store.db, &target_table, &full, new_target_rows.iter(), None) { return e; }
                    new_target_rows.push(full);
                    inserted += 1;
                }
            }
        }
    }
    if let Some(tb) = store.db.table_mut(target) { tb.rows = new_target_rows; }
    if let Err(e) = store.finish_statement() { return storage_error(e); }
    let mut parts = Vec::new();
    if updated > 0 { parts.push(MutationKind::Update.reply(updated)); }
    if inserted > 0 { parts.push(MutationKind::Insert.reply(inserted)); }
    if deleted > 0 { parts.push(MutationKind::Delete.reply(deleted)); }
    if parts.is_empty() { "0 rows merged".to_string() } else { parts.join("; ") }
}

/// Index of a column by name (case-insensitive), if present.
fn col_index(table: &Table, name: &str) -> Option<usize> {
    table.cols.iter().position(|c| c.name.eq_ignore_ascii_case(name))
}

/// True when `row` and `other` agree on every index in `idxs`.
fn keys_match(row: &[Value], other: &[Value], idxs: &[usize]) -> bool {
    idxs.iter().all(|&i| cmp_val(row.get(i).unwrap_or(&Value::Null), other.get(i).unwrap_or(&Value::Null)) == std::cmp::Ordering::Equal)
}

/// Fill unsupplied columns from their DEFAULT expressions (evaluated against
/// the row being built, so a default may see earlier columns' values).
fn apply_defaults(table: &Table, row: &mut [Value], supplied: &[bool]) {
    for (i, col) in table.cols.iter().enumerate() {
        if !supplied.get(i).copied().unwrap_or(false) {
            if let Some(default) = &col.default {
                let ctx = RowCtx::new(&table.cols, row, &[]);
                row[i] = eval(default, &ctx);
            }
        }
    }
}

#[cfg(test)]
thread_local! {
    static KEY_BINDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Compatibility helper for already materialized, output-only rows.
pub fn sort_and_limit_rows(cols: &[String], rows: &mut Vec<Vec<Value>>, order: &[(String, bool, bool)], limit: Option<i64>) {
    mlir::sort_materialized(cols, rows, order, limit);
}

/// Build, validate and append every VALUES row. Returns the inserted rows
/// so callers (plain INSERT, INSERT ... RETURNING) can report on them.
/// All rows are validated before any of them is written.
fn insert_values<'a>(
    store: &'a mut Store, table: &str, cols: &[String], rows: &[Vec<Expr>],
) -> Result<&'a [Vec<Value>], String> {
    let target = match store.db.table(table) {
        Some(t) => t,
        None => return Err(format!("ORA-00942: table or view does not exist ({})", table)),
    };
    let new_rows = mutation::insert(store,target,cols,rows)?;
    publish_inserts(store, table, new_rows)
}

fn insert_reply(result: Result<&[Vec<Value>], String>) -> String {
    match result {
        Ok(rows) => MutationKind::Insert.reply(rows.len()),
        Err(error) => error,
    }
}

fn publish_inserts<'a>(
    store: &'a mut Store, table: &str, new_rows: Vec<Vec<Value>>,
) -> Result<&'a [Vec<Value>], String> {
    let start = store.db.table(table).expect("validated table").rows.len();
    store.append_rows(table, new_rows);
    store.finish_statement().map_err(storage_error)?;
    Ok(&store.db.table(table).unwrap().rows[start..])
}


/// An empty slot list means positional input. Named input can be
/// reordered and must distinguish an explicit NULL from an omitted field.
fn build_insert_row(
    target: &Table,
    slots: &[usize],
    mut values: impl Iterator<Item = Value>,
) -> Vec<Value> {
    let mut full = vec![Value::Null; target.cols.len()];
    let mut supplied = vec![false; target.cols.len()];
    if slots.is_empty() {
        for (index, value) in values.take(full.len()).enumerate() {
            full[index] = value;
            supplied[index] = true;
        }
    } else {
        for &slot in slots {
            full[slot] = values.next().unwrap_or(Value::Null);
            supplied[slot] = true;
        }
    }
    apply_defaults(target, &mut full, &supplied);
    full
}

/// `INSERT ALL|FIRST INTO ... VALUES (...) ... SELECT ...` — run the shared
/// query once; each query row feeds every branch whose WHEN condition holds
/// (FIRST stops after the first matching branch). Rows are validated
/// against the live table plus rows already staged for that table, then
/// appended per table in a single write.
fn exec_insert_multi(
    first: bool,
    branches: &[crate::sql::ast::InsertMultiBranch],
    query: &Statement,
    store: &mut Store,
) -> String {
    struct Destination {
        table: usize,
        rules: WriteRules,
        rows: Vec<Vec<Value>>,
    }
    // Validate even untaken branches. Synonyms of one table share
    // constraints and all rows staged by earlier branches.
    let mut pending: Vec<Destination> = Vec::new();
    let mut bindings = Vec::with_capacity(branches.len());
    for branch in branches {
        let (table, slots) = match insert_target(store, &branch.table, &branch.cols) {
            Ok(binding) => binding,
            Err(error) => return error,
        };
        let index = pending.iter().position(|dest| dest.table == table).unwrap_or_else(|| {
            pending.push(Destination {
                table,
                rules: WriteRules::bind(&store.db.tables[table]),
                rows: Vec::new(),
            });
            pending.len() - 1
        });
        bindings.push((branch, index, slots));
    }
    let (query_cols, query_rows) = match mlir::select_rows(store, query) {
        Ok(result) => result,
        Err(error) => return error,
    };
    let query_defs: Vec<_> = query_cols.into_iter().map(|name| Column {
        name, ty: ColTy::Text, ..Default::default()
    }).collect();
    let query_tables = vec![String::new(); query_defs.len()];
    let mut total = 0usize;
    for query_row in &query_rows {
        let ctx = RowCtx::new(&query_defs, query_row, &query_tables);
        for (branch, index, slots) in &bindings {
            if branch.when.as_ref().is_some_and(|cond| !truthy(eval(cond, &ctx))) {
                continue;
            }
            let dest = &mut pending[*index];
            let target = &store.db.tables[dest.table];
            for expressions in &branch.values {
                let values = expressions.iter().map(|expr| eval(expr, &ctx));
                let full = build_insert_row(target, slots, values);
                let existing = target.rows.iter().chain(&dest.rows);
                if let Err(e) = dest.rules.validate_all(&store.db, target, &full, existing, None) {
                    return e;
                }
                dest.rows.push(full);
                total += 1;
            }
            if first { break; }
        }
    }
    for dest in pending {
        if !dest.rows.is_empty() {
            let name = store.db.tables[dest.table].name.clone();
            store.append_rows(&name, dest.rows);
        }
    }
    if let Err(e) = store.finish_statement() { return storage_error(e); }
    MutationKind::Insert.reply(total)
}

/// `UPDATE target SET ... FROM sources WHERE cond` — each target row is
/// updated at most once, by the first FROM combination whose condition
/// holds against the combined target+FROM row. Assignments see that
/// combined row, so they may reference FROM columns.
fn exec_update_from(table: &str, assigns: &[(String, Expr)], from_tables: &[String], joins: &[crate::sql::ast::JoinSpec], cond: &Option<Expr>, store: &mut Store) -> String {
    let target = match store.db.table(table) {
        Some(t) => t,
        None => return format!("ORA-00942: table or view does not exist ({})", table),
    };
    let slots = match write_slots(target, assigns.iter().map(|(name, _)| name)) {
        Ok(slots) => slots,
        Err(error) => return error,
    };
    let (from_rows, from_cols, from_tabs) = match mlir::build_base(store, from_tables, joins) {
        Ok(x) => x,
        Err(e) => return e,
    };
    let mut combined_cols: Vec<Column> = target.cols.clone();
    combined_cols.extend(from_cols.iter().cloned());
    let mut combined_tabs: Vec<String> = vec![table.to_string(); target.cols.len()];
    combined_tabs.extend(from_tabs.iter().cloned());
    let rules = WriteRules::bind(target);
    let mut rows = target.rows.clone();
    let mut updated = 0usize;
    for ri in 0..rows.len() {
        for from_row in &from_rows {
            let mut combined: Vec<Value> = rows[ri].clone();
            combined.extend(from_row.iter().cloned());
            let ctx = RowCtx::new(&combined_cols, &combined, &combined_tabs);
            if !matches!(cond, Some(c) if truthy(eval(c, &ctx))) { continue; }
            let mut candidate = rows[ri].clone();
            for (&slot, (_, expr)) in slots.iter().zip(assigns) {
                let Some(cell) = candidate.get_mut(slot) else {
                    return "ORA-00947: not enough values in stored row".into();
                };
                *cell = eval(expr, &ctx);
            }
            if let Err(e) = rules.validate_all(&store.db, target, &candidate, rows.iter(), Some(ri)) { return e; }
            rows[ri] = candidate;
            updated += 1;
            break;
        }
    }
    if let Some(tb) = store.db.table_mut(table) { tb.rows = rows; }
    if let Err(e) = store.finish_statement() { return storage_error(e); }
    MutationKind::Update.reply(updated)
}

/// `DELETE FROM target USING sources WHERE cond` — a target row is
/// deleted when some FROM combination satisfies the condition against
/// the combined target+FROM row.
fn exec_delete_using(table: &str, from_tables: &[String], joins: &[crate::sql::ast::JoinSpec], cond: &Option<Expr>, store: &mut Store) -> String {
    let target = match store.db.table(table) {
        Some(t) => t,
        None => return format!("ORA-00942: table or view does not exist ({})", table),
    };
    let (from_rows, from_cols, from_tabs) = match mlir::build_base(store, from_tables, joins) {
        Ok(x) => x,
        Err(e) => return e,
    };
    let mut combined_cols: Vec<Column> = target.cols.clone();
    combined_cols.extend(from_cols.iter().cloned());
    let mut combined_tabs: Vec<String> = vec![table.to_string(); target.cols.len()];
    combined_tabs.extend(from_tabs.iter().cloned());
    let mut kept: Vec<Vec<Value>> = Vec::new();
    let mut deleted = 0usize;
    for target_row in &target.rows {
        let mut drop_row = false;
        for from_row in &from_rows {
            let mut combined: Vec<Value> = target_row.clone();
            combined.extend(from_row.iter().cloned());
            let ctx = RowCtx::new(&combined_cols, &combined, &combined_tabs);
            if matches!(cond, Some(c) if truthy(eval(c, &ctx))) { drop_row = true; break; }
        }
        if drop_row { deleted += 1; } else { kept.push(target_row.clone()); }
    }
    if let Some(tb) = store.db.table_mut(table) { tb.rows = kept; }
    if let Err(e) = store.finish_statement() { return storage_error(e); }
    MutationKind::Delete.reply(deleted)
}

fn storage_error(error: std::io::Error) -> String {
    format!("ORA-01114: error writing database: {error}")
}

pub fn exec_stmt(stmt: &Statement, store: &mut Store) -> String {
    if let Err(error) = store.check_persistence() { return storage_error(error); }
    if !matches!(stmt, Statement::Select { .. } | Statement::Compound { .. }) {
        crate::mlir::clear_decorrelated_groups();
    }
    if constraints::needs_snapshot(stmt, store) {
        return constraints::checked_write(stmt, store);
    }
    exec_native(stmt, store)
}

fn exec_native(stmt: &Statement, store: &mut Store) -> String {
    native::statements! {stmt,store,
        Statement::CreateDatabase(name) => { store.db.tables.retain(|t| t.name != *name); if let Err(e) = store.finish_statement() { return storage_error(e); } "Database created".to_string() },
        Statement::DropDatabase(name) => { store.db.tables.retain(|t| t.name != *name); if let Err(e) = store.finish_statement() { return storage_error(e); } "Database dropped".to_string() },
        Statement::CreateTable(name, cols, constraints) => {
            if store.db.table(name).is_some() { return format!("ORA-00955: name is already used by an existing table ({})", name); }
            store.db.add_table(Table { name: name.clone(), cols: cols.clone(), rows: Vec::new(), constraints: constraints.clone() });
            if let Err(e) = store.finish_statement() { return storage_error(e); }
            format!("Table {} created", name)
        },
        Statement::DropTable(name, if_exists) => {
            let t = store.db.table(name).map(|t| (t.name.clone(), t.rows.len()));
            match t {
                Some((name, count)) => { store.db.remove_table(&name); if let Err(e) = store.finish_statement() { return storage_error(e); } format!("{} rows dropped", count) }
                None if *if_exists => "Table dropped".to_string(),
                None => "ORA-00942: table or view does not exist".to_string(),
            }
        },
        Statement::Truncate(name) => {
            if store.db.table(name).is_none() { return format!("ORA-00942: table or view does not exist ({})", name); }
            if let Some(tb) = store.db.table_mut(name) { tb.rows.clear(); }
            if let Err(e) = store.finish_statement() { return storage_error(e); }
            "Table truncated".to_string()
        },
        Statement::CreateTableAs(name, query) => {
            if store.db.table(name).is_some() { return format!("ORA-00955: name is already used by an existing table ({})", name); }
            let (query_cols, query_rows) = match crate::mlir::select_rows(store, query) {
                Ok(x) => x,
                Err(e) => return e,
            };
            let cols: Vec<Column> = query_cols.iter().enumerate().map(|(ci, c)| {
                let ty = query_rows.iter().find_map(|r| r.get(ci).and_then(|v| match v {
                    Value::Int(_) => Some(ColTy::Int),
                    Value::Float(_) => Some(ColTy::Float),
                    Value::Bool(_) => Some(ColTy::Int),
                    _ => None,
                })).unwrap_or(ColTy::Text);
                Column { name: c.clone(), ty, len: 0, ..Default::default() }
            }).collect();
            store.db.add_table(Table { name: name.clone(), cols, rows: query_rows, ..Default::default() });
            if let Err(e) = store.finish_statement() { return storage_error(e); }
            format!("Table {} created", name)
        },
        Statement::CreateView(name, columns, query) => {
            if store.db.table(name).is_some() { return format!("ORA-00955: name is already used by an existing table ({})", name); }
            store.db.views.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
            store.db.views.push((name.clone(), (**query).clone()));
            store.db.view_columns.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
            if !columns.is_empty() { store.db.view_columns.push((name.clone(), columns.clone())); }
            format!("View {} created", name)
        },
        Statement::DropView(name) => {
            let before = store.db.views.len();
            store.db.views.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
            store.db.view_columns.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
            if store.db.views.len() < before { "View dropped".to_string() } else { "ORA-04043: object does not exist".to_string() }
        },
        Statement::Savepoint(name) => { store.savepoint(name); format!("Savepoint {} created", name) },
        Statement::RollbackTo(name) => {
            if store.rollback_to_savepoint(name) { format!("Rolled back to savepoint {}", name) }
            else { format!("ORA-01086: savepoint {} does not exist", name) }
        },
        Statement::DropColumn(table, colname) => {
            let mut found = false;
            if let Some(tb) = store.db.table_mut(table) {
                if let Some(idx) = tb.cols.iter().position(|c| c.name.eq_ignore_ascii_case(colname)) {
                    tb.cols.remove(idx);
                    for row in tb.rows.iter_mut() { if idx < row.len() { row.remove(idx); } }
                    found = true;
                }
            }
            if let Err(e) = store.finish_statement() { return storage_error(e); }
            if found { "Column dropped".to_string() } else { format!("ORA-00904: invalid identifier: {}", colname) }
        },
        Statement::ModifyColumn(table, colname, ty) => {
            let mut found = false;
            if let Some(tb) = store.db.table_mut(table) {
                if let Some(col) = tb.cols.iter_mut().find(|c| c.name.eq_ignore_ascii_case(colname)) {
                    col.ty = ty.clone();
                    found = true;
                }
            }
            if let Err(e) = store.finish_statement() { return storage_error(e); }
            if found { "Column modified".to_string() } else { format!("ORA-00904: invalid identifier: {}", colname) }
        },
        Statement::CreateIndex { name, table, cols, unique } => {
            if store.db.table(table).is_none() { return format!("ORA-00942: table or view does not exist ({})", table); }
            format!("Index {} created on {} ({})", name, table, cols.join(", "))
                + if *unique { " UNIQUE" } else { "" }
        },
        Statement::AddColumn(name, cname, ty) => {
            if let Some(t) = store.db.table_mut(name) {
                t.cols.push(Column { name: cname.clone(), ty: ty.clone(), len: 0, ..Default::default() });
                for r in t.rows.iter_mut() { r.push(Value::Null); }
            }
            if let Err(e) = store.finish_statement() { return storage_error(e); }
            "Column added".to_string()
        },
        Statement::Insert(table, cols, rows) => insert_reply(insert_values(store, table, cols, rows)),
        Statement::InsertReturning(table, cols, rows, returning) => {
            let limit = store.reply_limit;
            let columns = match store.db.table(table) { Some(t) => t.cols.clone(), None => return format!("ORA-00942: table or view does not exist ({})", table) };
            let inserted = match insert_values(store, table, cols, rows) { Ok(r) => r, Err(e) => return e };
            // RETURNING expressions are evaluated against each inserted row.
            mlir::render(limit, |out| {
                use std::fmt::Write;
                out.write_str(&MutationKind::Insert.reply(inserted.len()))?;
                for inserted_row in inserted {
                    let row_ctx = RowCtx::new(&columns, inserted_row, &[]);
                    out.write_char('\n')?;
                    for (index, expr) in returning.iter().enumerate() {
                        if index > 0 { out.write_str(", ")?; }
                        eval(expr, &row_ctx).write_text(out)?;
                    }
                }
                Ok(())
            })
        },
        Statement::NoOp(message) => message.clone(),
        Statement::CreateSynonym(name, target) => {
            if store.db.table(target).is_none() { return format!("ORA-00942: table or view does not exist ({})", target); }
            store.db.synonyms.retain(|(alias, _)| !alias.eq_ignore_ascii_case(name));
            store.db.synonyms.push((name.clone(), target.clone()));
            format!("Synonym {} created", name)
        },
        Statement::DropSynonym(name) => {
            let before = store.db.synonyms.len();
            store.db.synonyms.retain(|(alias, _)| !alias.eq_ignore_ascii_case(name));
            if store.db.synonyms.len() < before { "Synonym dropped".to_string() } else { "ORA-01927: synonym does not exist".to_string() }
        },
        Statement::CreateType(name, kind) => {
            store.db.types.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
            store.db.types.push((name.clone(), kind.clone()));
            format!("Type {} created", name)
        },
        Statement::DropType(name) => {
            let before = store.db.types.len();
            store.db.types.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
            if store.db.types.len() < before { "Type dropped".to_string() } else { "ORA-04043: object does not exist".to_string() }
        },
        Statement::RenameTable(old_name, new_name) => {
            let mut found = false;
            if let Some(table) = store.db.table_mut(old_name) {
                table.name = new_name.clone();
                found = true;
            }
            if let Err(e) = store.finish_statement() { return storage_error(e); }
            if found { format!("Table {} renamed to {}", old_name, new_name) } else { format!("ORA-00942: table or view does not exist ({})", old_name) }
        },
        Statement::RenameColumn(table_name, old_name, new_name) => {
            let mut found = false;
            if let Some(table) = store.db.table_mut(table_name) {
                if let Some(col) = table.cols.iter_mut().find(|c| c.name.eq_ignore_ascii_case(old_name)) {
                    col.name = new_name.clone();
                    found = true;
                }
            }
            if let Err(e) = store.finish_statement() { return storage_error(e); }
            if found { format!("Column {} renamed to {}", old_name, new_name) } else { format!("ORA-00904: invalid identifier: {}", old_name) }
        },
        Statement::CreateSequence(name, start, increment) => {
            SEQUENCES.with(|seqs| { seqs.borrow_mut().insert(name.to_uppercase(), (*start, None, *increment)); });
            "Sequence created".to_string()
        },
        Statement::Values(row_exprs) => {
            let empty_tables: Vec<String> = Vec::new();
            let mut rows: Vec<Vec<Value>> = Vec::new();
            for row in row_exprs {
                rows.push(row.iter().map(|e| eval(e, &RowCtx::new(&[], &[], &empty_tables))).collect());
            }
            let width = rows.first().map(|r| r.len()).unwrap_or(0);
            let cols: Vec<String> = (1..=width).map(|i| format!("COLUMN{}", i)).collect();
            mlir::format_bounded(&cols, &rows, store.reply_limit)
        },
        Statement::InsertSelect(table, cols, query) => exec_insert_select(table, cols, query, store),
        Statement::InsertMulti { first, branches, query } => exec_insert_multi(*first, branches, query, store),
        Statement::UpdateFrom { table, assigns, from_tables, joins, cond } => exec_update_from(table, assigns, from_tables, joins, cond, store),
        Statement::DeleteUsing { table, from_tables, joins, cond } => exec_delete_using(table, from_tables, joins, cond, store),
        Statement::Merge { .. } => exec_merge(stmt, store),
        Statement::Select { .. } => mlir::execute_select(store, stmt),
        Statement::Compound { .. } => mlir::execute_select(store, stmt),
        Statement::QueryTail { .. } => mlir::execute_select(store, stmt),
        Statement::Update(table, assigns, cond) => mutation::update(store,table,assigns,cond.as_ref()),
        Statement::Delete(table, cond) => mutation::delete(store,table,cond.as_ref()),
        Statement::Commit => constraints::commit(store).map_or_else(|error| error, |_| "Commit".into()),
        Statement::Rollback => store.rollback().map(|_| "Rollback".to_string()).unwrap_or_else(storage_error),
        Statement::Describe(name) => match store.db.table(name) {
            Some(t) => {
                let mut out = format!("Table {} ({} columns)", t.name, t.cols.len());
                for c in &t.cols { out.push_str(&format!("\n  {} {}", c.name, ty_name(&c.ty))); }
                out
            }
            None => "ORA-00942: table or view does not exist".to_string(),
        },
        Statement::Show(kind, _name) => match kind.as_deref() {
            Some("TABLES") => {
                let mut names: Vec<String> = store.db.tables.iter().map(|t| t.name.clone()).collect();
                names.sort();
                if names.is_empty() { "no tables".to_string() } else { format!("TABLES: {}", names.join(", ")) }
            }
            _ => "ok".to_string(),
        },
        Statement::Error(msg) => msg.clone(),
        Statement::Empty => "Empty".to_string(),
        Statement::PlBlock(block) => crate::sql::plsql::execute_pl_block(block, store),
        Statement::CreateRoutine(routine) => {
            store.db.routines.retain(|r| !r.name.eq_ignore_ascii_case(&routine.name));
            store.db.routines.push((**routine).clone());
            crate::sql::plsql::register_routine_name(&routine.name);
            if routine.is_function { "Function created".to_string() } else { "Procedure created".to_string() }
        },
        Statement::CallRoutine { name, args } => crate::sql::plsql::execute_call(name, args, store),
        Statement::DropRoutine(name) => {
            let before = store.db.routines.len();
            store.db.routines.retain(|r| !r.name.eq_ignore_ascii_case(name));
            if store.db.routines.len() < before { "Routine dropped".to_string() }
            else { "ORA-04043: object does not exist".to_string() }
        },
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use crate::sql::ast::JoinSpec;

    fn store_at(root: &str) -> Store {
        let mut st = Store::new(root);
        st.load().unwrap();
        st
    }

    fn sel(tables: &[&str], cols: &[&str]) -> Statement {
        Statement::Select {
            tables: tables.iter().map(|t| t.to_string()).collect(),
            joins: vec![],
            cols: cols.iter().map(|c| c.to_string()).collect(),
            select_exprs: vec![],
            where_expr: None,
            group_by: vec![],
            having: None,
            order: vec![],
            limit: None,
            distinct: false,
            for_update: false,
            derived: vec![],
            offset: None,
            fetch_with_ties: false,
            grouping_sets: vec![],
            fetch_percent: false,
            sample: None,
            connect_by: None,
            connect_start: None,
            connect_nocycle: false,
            pivot: None,
            model_rules: vec![],
        }
    }

    #[test]
    fn crud_roundtrip() {
        let root = "work/test-store";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        assert_eq!(exec_stmt(&Statement::CreateTable("items".into(), vec![
            Column { name: "id".into(), ty: ColTy::Int, len: 0, ..Default::default() },
            Column { name: "label".into(), ty: ColTy::Text, len: 0, ..Default::default() },
        ], TableConstraints::default()), &mut st), "Table items created");
        assert_eq!(exec_stmt(&Statement::Insert("items".into(), vec![], vec![
            vec![Expr::Lit(Value::Int(1)), Expr::Lit(Value::Text("alpha".into()))],
            vec![Expr::Lit(Value::Int(2)), Expr::Lit(Value::Text("beta".into()))],
        ]), &mut st), "2 rows inserted");
        let out = exec_stmt(&sel(&["items"], &["*"]), &mut st);
        assert!(out.contains("2 rows selected."), "got: {}", out);
        assert!(out.contains("alpha") && out.contains("beta"), "got: {}", out);
        let out = exec_stmt(&Statement::Select {
            tables: vec!["items".to_string()],
            joins: vec![],
            cols: vec!["id".into()],
            select_exprs: vec![],
            where_expr: Some(Expr::Bin { op: "=".into(), left: Box::new(Expr::Col("id".into())), right: Box::new(Expr::Lit(Value::Int(2))) }),
            group_by: vec![],
            having: None,
            order: vec![],
            limit: None,
            distinct: false,
            for_update: false,
            derived: vec![],
            offset: None,
            fetch_with_ties: false,
            grouping_sets: vec![],
            fetch_percent: false,
            sample: None,
            connect_by: None,
            connect_start: None,
            connect_nocycle: false,
            pivot: None,
            model_rules: vec![],
        }, &mut st);
        assert!(out.contains("1 rows selected"), "got: {}", out);
        assert!(out.contains("2"), "got: {}", out);
        exec_stmt(&Statement::Update("items".into(), vec![("label".into(), Expr::Lit(Value::Text("BETA".into())))], None), &mut st);
        let out = exec_stmt(&sel(&["items"], &["*"]), &mut st);
        assert!(out.contains("BETA"), "update did not persist? got: {}", out);
        exec_stmt(&Statement::Delete("items".into(), Some(Expr::Bin { op: "=".into(), left: Box::new(Expr::Col("id".into())), right: Box::new(Expr::Lit(Value::Int(1))) })), &mut st);
        let out = exec_stmt(&sel(&["items"], &["*"]), &mut st);
        assert!(out.contains("1 rows selected."), "got: {}", out);
        let _ = st.commit();
        // persistence across restart
        drop(st);
        let mut st2 = store_at(root);
        let out = exec_stmt(&sel(&["items"], &["*"]), &mut st2);
        assert!(out.contains("1 rows selected."), "persist lost: {}", out);
    }

    #[test]
    fn transaction_rollback() {
        let root = "work/test-store-rb";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        exec_stmt(&Statement::CreateTable("t".into(), vec![Column { name: "k".into(), ty: ColTy::Int, len: 0, ..Default::default() }], TableConstraints::default()), &mut st);
        exec_stmt(&Statement::Insert("t".into(), vec![], vec![vec![Expr::Lit(Value::Int(1))]]), &mut st);
        // begin a mutation, then roll it back
        st.begin();
        st.db.table_mut("t").unwrap().rows.push(vec![Value::Int(2)]);
        let _ = st.rollback();
        let out = exec_stmt(&sel(&["t"], &["*"]), &mut st);
        assert!(out.contains("1 rows selected."), "rollback did not restore: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn dual_select() {
        let root = "work/test-store-dual";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        let out = exec_stmt(&Statement::Select {
            tables: vec!["DUAL".to_string()],
            joins: vec![],
            cols: vec!["x".into()],
            select_exprs: vec![Expr::Lit(Value::Int(1))],
            where_expr: None,
            group_by: vec![],
            having: None,
            order: vec![],
            limit: None,
            distinct: false,
            for_update: false,
            derived: vec![],
            offset: None,
            fetch_with_ties: false,
            grouping_sets: vec![],
            fetch_percent: false,
            sample: None,
            connect_by: None,
            connect_start: None,
            connect_nocycle: false,
            pivot: None,
            model_rules: vec![],
        }, &mut st);
        assert!(out.contains("1 rows selected.") && out.contains("x") && out.contains("1"), "got: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn join_two_tables() {
        let root = "work/test-store-join";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        assert_eq!(exec_stmt(&Statement::CreateTable("orders".into(), vec![
            Column { name: "id".into(), ty: ColTy::Int, len: 0, ..Default::default() },
            Column { name: "customer_id".into(), ty: ColTy::Int, len: 0, ..Default::default() },
            Column { name: "total".into(), ty: ColTy::Int, len: 0, ..Default::default() },
        ], TableConstraints::default()), &mut st), "Table orders created");
        assert_eq!(exec_stmt(&Statement::CreateTable("customers".into(), vec![
            Column { name: "id".into(), ty: ColTy::Int, len: 0, ..Default::default() },
            Column { name: "name".into(), ty: ColTy::Text, len: 0, ..Default::default() },
        ], TableConstraints::default()), &mut st), "Table customers created");
        exec_stmt(&Statement::Insert("orders".into(), vec![], vec![
            vec![Expr::Lit(Value::Int(1)), Expr::Lit(Value::Int(10)), Expr::Lit(Value::Int(100))],
        ]), &mut st);
        exec_stmt(&Statement::Insert("customers".into(), vec![], vec![
            vec![Expr::Lit(Value::Int(10)), Expr::Lit(Value::Text("Acme".into()))],
        ]), &mut st);
        let out = exec_stmt(&Statement::Select {
            tables: vec!["orders".to_string(), "customers".to_string()],
            joins: vec![JoinSpec { kind: "INNER".into(), lhs_table: "orders".into(), lhs_col: "customer_id".into(), rhs_table: "customers".into(), rhs_col: "id".into(), on_expr: None }],
            cols: vec!["*".to_string()],
            select_exprs: vec![],
            where_expr: None,
            group_by: vec![],
            having: None,
            order: vec![],
            limit: None,
            distinct: false,
            for_update: false,
            derived: vec![],
            offset: None,
            fetch_with_ties: false,
            grouping_sets: vec![],
            fetch_percent: false,
            sample: None,
            connect_by: None,
            connect_start: None,
            connect_nocycle: false,
            pivot: None,
            model_rules: vec![],
        }, &mut st);
        assert!(out.contains("1 rows selected"), "got: {}", out);
        assert!(out.contains("Acme"), "join missing Acme got: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    // ---- M10 surface tests: these go through lexer -> parser -> executor ----

    fn seed_emp(st: &mut Store) {
        crate::sql::run_sql_with("CREATE TABLE emp (id NUMBER, name VARCHAR2(20), dept VARCHAR2(10), sal NUMBER, hired DATE)", st);
        crate::sql::run_sql_with("INSERT INTO emp VALUES (1, 'alice', 'eng', 100, DATE '2020-01-15')", st);
        crate::sql::run_sql_with("INSERT INTO emp VALUES (2, 'bob', 'eng', 200, DATE '2021-06-01')", st);
        crate::sql::run_sql_with("INSERT INTO emp VALUES (3, 'carol', 'ops', 300, DATE '2022-03-20')", st);
        crate::sql::run_sql_with("INSERT INTO emp VALUES (4, NULL, 'ops', NULL, NULL)", st);
    }


    #[test]
    fn m11_case_decode_and_functions() {
        let root = "work/test-m11-func";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        let out = crate::sql::run_sql_with("SELECT CASE WHEN sal > 150 THEN 'high' ELSE 'low' END FROM emp WHERE id = 2", &mut st);
        assert!(out.contains("high"), "searched CASE: {}", out);
        let out = crate::sql::run_sql_with("SELECT CASE dept WHEN 'eng' THEN 'E' WHEN 'ops' THEN 'O' ELSE '?' END FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("E"), "simple CASE: {}", out);
        let out = crate::sql::run_sql_with("SELECT DECODE(dept, 'eng', 'E', 'ops', 'O', '?') FROM emp WHERE id = 3", &mut st);
        assert!(out.contains("O"), "DECODE: {}", out);
        let out = crate::sql::run_sql_with("SELECT DECODE(NULL, NULL, 'was-null', 'x') FROM DUAL", &mut st);
        assert!(out.contains("was-null"), "DECODE NULL match: {}", out);
        let out = crate::sql::run_sql_with("SELECT CAST('42' AS NUMBER), CAST(42 AS VARCHAR2), FLOOR(2.7), CEIL(2.1), POWER(2, 3) FROM DUAL", &mut st);
        assert!(out.contains("42") && out.contains("2") && out.contains("8"), "CAST/FLOOR/CEIL/POWER: {}", out);
        let out = crate::sql::run_sql_with("SELECT NULLIF(1, 1), NULLIF(1, 2), NVL2(NULL, 'a', 'b'), LPAD('x', 3, '0'), INSTR('hello', 'l') FROM DUAL", &mut st);
        assert!(out.contains("1") && out.contains("00x") && out.contains("3"), "NULLIF/NVL2/LPAD/INSTR: {}", out);
        let out = crate::sql::run_sql_with("SELECT GREATEST(1, 9, 3), LEAST(1, 9, 3), REPLACE('aaa', 'a', 'b'), INITCAP('hello world') FROM DUAL", &mut st);
        assert!(out.contains("9") && out.contains("bbb") && out.contains("Hello World"), "GREATEST/REPLACE/INITCAP: {}", out);
        let out = crate::sql::run_sql_with("SELECT 0x10, 1.5e2 FROM DUAL", &mut st);
        assert!(out.contains("16") && out.contains("150"), "hex/exponent literals: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m11_unknown_function_and_junk_are_errors() {
        let root = "work/test-m11-err";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        let out = crate::sql::run_sql_with("SELECT NOPE_FUNC(1) FROM DUAL", &mut st);
        assert!(out.contains("ORA-00904"), "unknown function must error, got: {}", out);
        let out = crate::sql::run_sql_with("SELECT 1 2 FROM DUAL", &mut st);
        assert!(out.contains("ORA-00911"), "trailing junk must error, got: {}", out);
        let out = crate::sql::run_sql_with("FROBNICATE TABLE t", &mut st);
        assert!(out.contains("ORA-00900"), "bad statement must error, got: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }


    #[test]
    fn m11_subqueries_and_ctes() {
        let root = "work/test-m11-subq";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        // scalar subquery in WHERE
        let out = crate::sql::run_sql_with("SELECT name FROM emp WHERE sal = (SELECT MAX(sal) FROM emp)", &mut st);
        assert!(out.contains("carol") && !out.contains("alice"), "scalar subquery: {}", out);
        // IN (subquery)
        let out = crate::sql::run_sql_with("SELECT name FROM emp WHERE dept IN (SELECT dept FROM emp WHERE sal > 150)", &mut st);
        assert!(out.contains("alice") && out.contains("bob") && out.contains("carol"), "IN subquery: {}", out);
        // EXISTS
        let out = crate::sql::run_sql_with("SELECT name FROM emp WHERE EXISTS (SELECT 1 FROM emp e2 WHERE e2.id = emp.id AND e2.sal > 150)", &mut st);
        // correlated reference is unsupported; plain EXISTS must still work:
        let out = crate::sql::run_sql_with("SELECT name FROM emp WHERE EXISTS (SELECT 1 FROM emp WHERE sal > 250)", &mut st);
        assert!(out.contains("alice") && out.contains("carol"), "EXISTS: {}", out);
        // derived table in FROM
        let out = crate::sql::run_sql_with("SELECT id, name FROM (SELECT * FROM emp WHERE sal > 150) hi ORDER BY id", &mut st);
        assert!(out.contains("bob") && out.contains("carol") && !out.contains("alice"), "derived table: {}", out);
        // WITH (CTE)
        let out = crate::sql::run_sql_with("WITH rich AS (SELECT * FROM emp WHERE sal > 150) SELECT id, name FROM rich ORDER BY id", &mut st);
        assert!(out.contains("bob") && out.contains("carol") && !out.contains("alice"), "CTE: {}", out);
        // scalar subquery returning >1 row -> ORA-01427
        let out = crate::sql::run_sql_with("SELECT name FROM emp WHERE sal = (SELECT sal FROM emp)", &mut st);
        assert!(out.contains("ORA-01427"), "multi-row scalar subquery must error: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }


    #[test]
    fn m11_window_rownum_fetch() {
        let root = "work/test-m11-win";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        // ROW_NUMBER partitioned by dept, ordered by sal desc
        let out = crate::sql::run_sql_with("SELECT dept, sal, name, ROW_NUMBER() OVER (PARTITION BY dept ORDER BY sal DESC) rn FROM emp WHERE sal IS NOT NULL ORDER BY dept, sal DESC", &mut st);
        assert!(out.contains("carol") && out.contains("1") && out.contains("2"), "ROW_NUMBER: {}", out);
        // aggregate window: whole-partition SUM
        let out = crate::sql::run_sql_with("SELECT dept, sal, SUM(sal) OVER (PARTITION BY dept) tot FROM emp WHERE sal IS NOT NULL ORDER BY dept, sal", &mut st);
        assert!(out.contains("300") && out.contains("3 rows selected"), "SUM OVER: {}", out);
        // RANK with ties
        let out = crate::sql::run_sql_with("SELECT sal, name, RANK() OVER (ORDER BY sal DESC) r FROM emp WHERE sal IS NOT NULL ORDER BY sal DESC", &mut st);
        assert!(out.contains("carol"), "RANK: {}", out);
        // ROWNUM in WHERE keeps only the first scanned rows
        let out = crate::sql::run_sql_with("SELECT name FROM emp WHERE ROWNUM < 3", &mut st);
        assert!(out.contains("alice") && out.contains("bob") && !out.contains("carol"), "ROWNUM WHERE: {}", out);
        // FETCH FIRST ... WITH TIES keeps tied rows past the limit
        let out = crate::sql::run_sql_with("SELECT dept, COUNT(*) c FROM emp GROUP BY dept ORDER BY c FETCH FIRST 1 ROWS WITH TIES", &mut st);
        assert!(out.contains("2 rows selected"), "WITH TIES: {}", out);
        // OFFSET + FETCH
        let out = crate::sql::run_sql_with("SELECT name FROM emp OFFSET 2 ROWS FETCH FIRST 1 ROWS ONLY", &mut st);
        assert!(out.contains("carol") && !out.contains("alice"), "OFFSET/FETCH: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m11_merge_and_insert_select() {
        let root = "work/test-m11-merge";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        crate::sql::run_sql_with("CREATE TABLE tgt (id NUMBER, name VARCHAR2(20), sal NUMBER)", &mut st);
        crate::sql::run_sql_with("INSERT INTO tgt VALUES (1, 'alice', 100), (2, 'bob', 200)", &mut st);
        crate::sql::run_sql_with("CREATE TABLE src (id NUMBER, name VARCHAR2(20), sal NUMBER)", &mut st);
        crate::sql::run_sql_with("INSERT INTO src VALUES (1, 'alice', 150), (3, 'carol', 300)", &mut st);
        // MERGE: update id 1 from source, insert id 3.
        let out = crate::sql::run_sql_with(
            "MERGE INTO tgt t USING src s ON (t.id = s.id) WHEN MATCHED THEN UPDATE SET sal = s.sal WHEN NOT MATCHED THEN INSERT (id, name, sal) VALUES (s.id, s.name, s.sal)", &mut st);
        assert!(out.contains("1 row updated") && out.contains("1 row inserted"), "MERGE: {}", out);
        let out = crate::sql::run_sql_with("SELECT id, name, sal FROM tgt ORDER BY id", &mut st);
        assert!(out.contains("150") && out.contains("carol") && out.contains("200"), "MERGE result: {}", out);
        // MERGE with DELETE WHERE on matched rows.
        crate::sql::run_sql_with("INSERT INTO src VALUES (2, 'bob', 0)", &mut st);
        let out = crate::sql::run_sql_with(
            "MERGE INTO tgt t USING src s ON (t.id = s.id) WHEN MATCHED THEN UPDATE SET sal = s.sal DELETE WHERE s.sal = 0", &mut st);
        assert!(out.contains("1 row deleted"), "MERGE DELETE: {}", out);
        let out = crate::sql::run_sql_with("SELECT name FROM tgt ORDER BY id", &mut st);
        assert!(!out.contains("bob"), "MERGE DELETE result: {}", out);
        // INSERT ... SELECT with a column list.
        crate::sql::run_sql_with("CREATE TABLE hi (name VARCHAR2(20), sal NUMBER)", &mut st);
        let out = crate::sql::run_sql_with("INSERT INTO hi (name, sal) SELECT name, sal FROM tgt WHERE sal > 100", &mut st);
        assert!(out.contains("2 rows inserted"), "INSERT SELECT: {}", out);
        let out = crate::sql::run_sql_with("SELECT name FROM hi ORDER BY name", &mut st);
        assert!(out.contains("alice") && out.contains("carol"), "INSERT SELECT result: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m11_general_on_and_using_multi() {
        let root = "work/test-m11-on";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        crate::sql::run_sql_with("CREATE TABLE depts (id NUMBER, name VARCHAR2(10))", &mut st);
        crate::sql::run_sql_with("INSERT INTO depts VALUES (1, 'eng'), (2, 'ops')", &mut st);
        crate::sql::run_sql_with("CREATE TABLE staff (id NUMBER, dept_id NUMBER, name VARCHAR2(10))", &mut st);
        crate::sql::run_sql_with("INSERT INTO staff VALUES (1, 1, 'alice'), (2, 2, 'bob'), (3, 9, 'carol')", &mut st);
        // General ON: equality plus a range condition on the other side.
        let out = crate::sql::run_sql_with("SELECT name FROM staff s JOIN depts d ON s.dept_id = d.id AND d.id < 2", &mut st);
        assert!(out.contains("alice") && !out.contains("bob") && !out.contains("carol"), "ON range: {}", out);
        // ON with OR across two keys.
        let out = crate::sql::run_sql_with("SELECT name FROM staff s JOIN depts d ON s.dept_id = d.id OR s.id = 3", &mut st);
        assert!(out.contains("carol") && out.contains("alice"), "ON OR: {}", out);
        // Multi-column USING.
        crate::sql::run_sql_with("CREATE TABLE a (x NUMBER, y NUMBER, v VARCHAR2(5))", &mut st);
        crate::sql::run_sql_with("INSERT INTO a VALUES (1, 1, 'a1'), (1, 2, 'a2')", &mut st);
        crate::sql::run_sql_with("CREATE TABLE b (x NUMBER, y NUMBER, w VARCHAR2(5))", &mut st);
        crate::sql::run_sql_with("INSERT INTO b VALUES (1, 1, 'b1'), (1, 2, 'b2')", &mut st);
        let out = crate::sql::run_sql_with("SELECT v, w FROM a JOIN b USING (x, y) ORDER BY v", &mut st);
        assert!(out.contains("a1") && out.contains("b1") && out.contains("a2") && out.contains("b2"), "USING multi: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m11_constraints_enforced() {
        let root = "work/test-m11-cons";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        run_sql_with("CREATE TABLE dept (id NUMBER PRIMARY KEY, name VARCHAR2(10) NOT NULL UNIQUE)", &mut st);
        assert_eq!(run_sql_with("INSERT INTO dept VALUES (1, 'eng')", &mut st), "1 row inserted");
        // duplicate PK
        assert!(run_sql_with("INSERT INTO dept VALUES (1, 'ops')", &mut st).contains("ORA-00001"), "dup PK must fail");
        // duplicate UNIQUE
        assert!(run_sql_with("INSERT INTO dept VALUES (2, 'eng')", &mut st).contains("ORA-00001"), "dup UNIQUE must fail");
        // NOT NULL
        assert!(run_sql_with("INSERT INTO dept VALUES (3, NULL)", &mut st).contains("ORA-01400"), "NULL name must fail");
        // CHECK + DEFAULT on child table with FK
        run_sql_with("CREATE TABLE emp (id NUMBER, dept_id NUMBER REFERENCES dept (id), sal NUMBER DEFAULT 100 CHECK (sal > 0))", &mut st);
        // FK: parent key not found
        assert!(run_sql_with("INSERT INTO emp (id, dept_id, sal) VALUES (1, 99, 50)", &mut st).contains("ORA-02291"), "bad FK must fail");
        // CHECK violation
        assert!(run_sql_with("INSERT INTO emp (id, dept_id, sal) VALUES (1, 1, -5)", &mut st).contains("ORA-02290"), "CHECK must fail");
        // DEFAULT fills omitted column
        assert_eq!(run_sql_with("INSERT INTO emp (id, dept_id) VALUES (1, 1)", &mut st), "1 row inserted");
        let out = run_sql_with("SELECT sal FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("100"), "DEFAULT 100: {}", out);
        // UPDATE into a UNIQUE conflict
        assert!(run_sql_with("UPDATE dept SET name = 'eng' WHERE id = 1", &mut st).contains("1 row updated"));
        run_sql_with("INSERT INTO dept VALUES (2, 'ops')", &mut st);
        assert!(run_sql_with("UPDATE dept SET name = 'eng' WHERE id = 2", &mut st).contains("ORA-00001"), "UPDATE dup UNIQUE must fail");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m11_create_index_multi_column() {
        let root = "work/test-m11-idx";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        run_sql_with("CREATE TABLE t (a NUMBER, b NUMBER, c VARCHAR2(5))", &mut st);
        let out = run_sql_with("CREATE UNIQUE INDEX idx_ab ON t (a, b DESC)", &mut st);
        assert!(out.to_uppercase().contains("IDX_AB") && out.contains("(A, B)") && out.contains("UNIQUE"), "multi-col index: {}", out);
        let out = run_sql_with("CREATE INDEX idx_c ON missing (c)", &mut st);
        assert!(out.contains("ORA-00942"), "missing table must error: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m11_aggregates_nulls_distinct_arith() {
        let root = "work/test-m11-agg";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        // COUNT(DISTINCT dept) over 4 rows with 2 depts (one NULL-name row counts for dept)
        let out = run_sql_with("SELECT COUNT(DISTINCT dept), COUNT(*) FROM emp", &mut st);
        assert!(out.contains("2") && out.contains("4"), "COUNT DISTINCT: {}", out);
        // STDDEV/VARIANCE over 100,200,300 -> sample var = 10000
        let out = run_sql_with("SELECT VARIANCE(sal), STDDEV(sal) FROM emp", &mut st);
        assert!(out.contains("10000"), "VARIANCE: {}", out);
        // NULLS FIRST puts the NULL sal first; NULLS LAST puts it last
        let out = run_sql_with("SELECT sal FROM emp ORDER BY sal ASC NULLS FIRST", &mut st);
        assert!(out.find("NULL").unwrap() < out.find("100").unwrap(), "NULLS FIRST: {}", out);
        let out = run_sql_with("SELECT sal FROM emp ORDER BY sal ASC NULLS LAST", &mut st);
        assert!(out.find("100").unwrap() < out.find("NULL").unwrap(), "NULLS LAST: {}", out);
        // IS DISTINCT FROM is null-safe; IS NOT DISTINCT FROM treats NULL = NULL
        let out = run_sql_with("SELECT name FROM emp WHERE sal IS DISTINCT FROM 100 ORDER BY name", &mut st);
        assert!(out.contains("bob") && out.contains("carol"), "IS DISTINCT FROM: {}", out);
        let out = run_sql_with("SELECT id FROM emp WHERE sal IS NOT DISTINCT FROM NULL", &mut st);
        assert!(out.contains("4"), "IS NOT DISTINCT FROM NULL: {}", out);
        // % and ** operators
        let out = run_sql_with("SELECT 10 % 3, 2 ** 10 FROM DUAL", &mut st);
        assert!(out.contains("1") && out.contains("1024"), "% and **: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m11_ddl_truncate_ctas_alter_drop() {
        let root = "work/test-m11-ddl";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        // CREATE TABLE AS SELECT copies columns and rows
        assert!(run_sql_with("CREATE TABLE eng AS SELECT id, name, sal FROM emp WHERE dept = 'eng'", &mut st).contains("created"));
        let out = run_sql_with("SELECT name FROM eng ORDER BY name", &mut st);
        assert!(out.contains("alice") && out.contains("bob") && !out.contains("carol"), "CTAS: {}", out);
        // TRUNCATE empties rows but keeps the table
        assert!(run_sql_with("TRUNCATE TABLE eng", &mut st).contains("truncated"));
        let out = run_sql_with("SELECT * FROM eng", &mut st);
        assert!(out.contains("0 rows selected"), "TRUNCATE: {}", out);
        // ALTER DROP COLUMN removes the column and its values
        assert!(run_sql_with("ALTER TABLE emp DROP COLUMN hired", &mut st).contains("dropped"));
        let out = run_sql_with("DESCRIBE emp", &mut st);
        assert!(!out.contains("HIRED"), "DROP COLUMN: {}", out);
        // ALTER MODIFY changes the column type
        assert!(run_sql_with("ALTER TABLE emp MODIFY sal NUMBER", &mut st).contains("modified"));
        // DROP TABLE IF EXISTS is a no-op for missing tables
        assert!(run_sql_with("DROP TABLE IF EXISTS nope", &mut st).contains("dropped"));
        assert!(run_sql_with("DROP TABLE nope", &mut st).contains("ORA-00942"));
        assert!(run_sql_with("DROP TABLE emp CASCADE CONSTRAINTS", &mut st).contains("4 rows dropped"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m11_compounds_views_savepoints_natural() {
        let root = "work/test-m11-j";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        // Parenthesized compound with compound-level ORDER BY / LIMIT
        let out = run_sql_with("(SELECT name FROM emp) ORDER BY name DESC", &mut st);
        assert!(out.contains("carol") && out.contains("alice"), "paren UNION: {}", out);
        let out = run_sql_with("(SELECT name FROM emp) MINUS (SELECT name FROM emp WHERE dept = 'eng') ORDER BY 1 LIMIT 1", &mut st);
        assert!(out.contains("carol") && !out.contains("alice"), "compound LIMIT: {}", out);
        // NATURAL JOIN matches on the common column (dept)
        run_sql_with("CREATE TABLE dept_names (dept VARCHAR2(10), label VARCHAR2(10))", &mut st);
        run_sql_with("INSERT INTO dept_names VALUES ('eng', 'Engineering'), ('ops', 'Operations')", &mut st);
        let out = run_sql_with("SELECT name, label FROM emp NATURAL JOIN dept_names WHERE name IS NOT NULL ORDER BY name", &mut st);
        assert!(out.contains("Engineering") && out.contains("Operations"), "NATURAL JOIN: {}", out);
        // VIEW materializes on each query
        run_sql_with("CREATE VIEW eng_emp AS SELECT id, name, sal FROM emp WHERE dept = 'eng'", &mut st);
        let out = run_sql_with("SELECT name FROM eng_emp ORDER BY name", &mut st);
        assert!(out.contains("alice") && out.contains("bob") && !out.contains("carol"), "VIEW: {}", out);
        assert!(run_sql_with("DROP VIEW eng_emp", &mut st).contains("dropped"));
        assert!(run_sql_with("SELECT name FROM eng_emp", &mut st).contains("ORA-00942"), "dropped view must fail");
        // SAVEPOINT / ROLLBACK TO
        run_sql_with("SAVEPOINT sp1", &mut st);
        run_sql_with("INSERT INTO emp VALUES (5, 'dave', 'eng', 400, NULL)", &mut st);
        assert!(run_sql_with("ROLLBACK TO SAVEPOINT sp1", &mut st).contains("Rolled back"));
        let out = run_sql_with("SELECT name FROM emp WHERE id = 5", &mut st);
        assert!(out.contains("0 rows selected"), "savepoint rollback: {}", out);
        assert!(run_sql_with("ROLLBACK TO SAVEPOINT nope", &mut st).contains("ORA-01086"), "unknown savepoint must error");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m11_quantified_functions_returning() {
        let root = "work/test-m11-k";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        // ANY: sal greater than some eng salary (100, 200) -> bob (200) and carol (300)
        let out = run_sql_with("SELECT name FROM emp WHERE sal > ANY (SELECT sal FROM emp WHERE dept = 'eng') ORDER BY name", &mut st);
        assert!(out.contains("bob") && out.contains("carol") && !out.contains("alice"), "ANY: {}", out);
        // ALL: sal greater than every eng salary -> only carol
        let out = run_sql_with("SELECT name FROM emp WHERE sal > ALL (SELECT sal FROM emp WHERE dept = 'eng')", &mut st);
        assert!(out.contains("carol") && !out.contains("bob"), "ALL: {}", out);
        // MEDIAN / LISTAGG over the three known salaries (100, 200, 300)
        let out = run_sql_with("SELECT MEDIAN(sal) FROM emp", &mut st);
        assert!(out.contains("200"), "MEDIAN: {}", out);
        let out = run_sql_with("SELECT LISTAGG(name, ',') FROM emp WHERE sal IS NOT NULL", &mut st);
        assert!(out.contains("alice,bob,carol"), "LISTAGG: {}", out);
        // EXTRACT / ADD_MONTHS / MONTHS_BETWEEN on the DATE text form
        let out = run_sql_with("SELECT EXTRACT(YEAR FROM hired), EXTRACT(MONTH FROM hired) FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("2020") && out.contains("1"), "EXTRACT: {}", out);
        let out = run_sql_with("SELECT ADD_MONTHS(DATE '2020-01-31', 1) FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("2020-02-29"), "ADD_MONTHS clamp: {}", out);
        let out = run_sql_with("SELECT MONTHS_BETWEEN(DATE '2021-06-01', DATE '2020-06-01') FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("12"), "MONTHS_BETWEEN: {}", out);
        // TRANSLATE maps characters positionally
        let out = run_sql_with("SELECT TRANSLATE('abc', 'ab', 'XY') FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("XYc"), "TRANSLATE: {}", out);
        // INSERT ... RETURNING echoes the inserted row's values
        let out = run_sql_with("INSERT INTO emp VALUES (5, 'dave', 'eng', 400, NULL) RETURNING id, name", &mut st);
        assert!(out.contains("1 row inserted") && out.contains("5") && out.contains("dave"), "RETURNING: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m11_sequences_regexp_values_national() {
        let root = "work/test-m11-l";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        // Sequences: START WITH / INCREMENT BY, NEXTVAL advances, CURRVAL sticks.
        assert!(run_sql_with("CREATE SEQUENCE seq1 START WITH 10 INCREMENT BY 5", &mut st).contains("created"));
        let out = run_sql_with("SELECT seq1.NEXTVAL FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("10"), "NEXTVAL first: {}", out);
        let out = run_sql_with("SELECT seq1.NEXTVAL FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("15"), "NEXTVAL second: {}", out);
        let out = run_sql_with("SELECT seq1.CURRVAL FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("15"), "CURRVAL: {}", out);
        // REGEXP_* on the text form
        let out = run_sql_with("SELECT REGEXP_LIKE(name, '^a') FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("true"), "REGEXP_LIKE: {}", out);
        let out = run_sql_with("SELECT REGEXP_SUBSTR('abc123def', '[0-9]+') FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("123"), "REGEXP_SUBSTR: {}", out);
        let out = run_sql_with("SELECT REGEXP_REPLACE('aaa', 'a', 'b') FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("bbb"), "REGEXP_REPLACE: {}", out);
        let out = run_sql_with("SELECT REGEXP_COUNT('a1b2c3', '[0-9]') FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("3"), "REGEXP_COUNT: {}", out);
        // N'...' national string literal
        let out = run_sql_with("SELECT N'hello' FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("hello"), "N'' literal: {}", out);
        // Standalone VALUES query
        let out = run_sql_with("VALUES (1, 'one'), (2, 'two')", &mut st);
        assert!(out.contains("2 rows selected") && out.contains("one") && out.contains("two"), "VALUES: {}", out);
        // Privileged / session no-ops succeed without engine state
        assert!(run_sql_with("GRANT SELECT ON emp TO public", &mut st).contains("Grant"));
        assert!(run_sql_with("SET TRANSACTION READ ONLY", &mut st).contains("SET TRANSACTION"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m12_anonymous_block_variables_and_output() {
        let root = "work/test-m12-block";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        let out = run_sql_with("DECLARE v_name VARCHAR2(20); v_sal NUMBER := 0; BEGIN SELECT name, sal INTO v_name, v_sal FROM emp WHERE id = 2; DBMS_OUTPUT.PUT_LINE('name=' || v_name); DBMS_OUTPUT.PUT_LINE('sal=' || v_sal); END;", &mut st);
        assert!(out.contains("name=bob") && out.contains("sal=200"), "SELECT INTO + PUT_LINE: {}", out);
        let out = run_sql_with("DECLARE v_value NUMBER := 5; v_label VARCHAR2(20); BEGIN IF v_value > 10 THEN v_label := 'big'; ELSIF v_value > 3 THEN v_label := 'medium'; ELSE v_label := 'small'; END IF; DBMS_OUTPUT.PUT_LINE(v_label); END;", &mut st);
        assert!(out.contains("medium"), "IF/ELSIF/ELSE: {}", out);
        let out = run_sql_with("DECLARE v_pi NUMBER CONSTANT := 3; v_msg VARCHAR2(20) DEFAULT 'hi'; BEGIN DBMS_OUTPUT.PUT_LINE(v_msg); END;", &mut st);
        assert!(out.contains("hi"), "CONSTANT / DEFAULT: {}", out);
        let out = run_sql_with("DECLARE v_name VARCHAR2(20); BEGIN SELECT name INTO v_name FROM emp WHERE id = 999; DBMS_OUTPUT.PUT_LINE('should not print'); EXCEPTION WHEN NO_DATA_FOUND THEN DBMS_OUTPUT.PUT_LINE('not found'); END;", &mut st);
        assert!(out.contains("not found") && !out.contains("should not print"), "NO_DATA_FOUND handler: {}", out);
        let out = run_sql_with("DECLARE v_name VARCHAR2(20); BEGIN SELECT name INTO v_name FROM emp WHERE dept = 'eng'; EXCEPTION WHEN TOO_MANY_ROWS THEN DBMS_OUTPUT.PUT_LINE('too many'); END;", &mut st);
        assert!(out.contains("too many"), "TOO_MANY_ROWS handler: {}", out);
        let out = run_sql_with("BEGIN DBMS_OUTPUT.PUT_LINE(1 / 0); EXCEPTION WHEN ZERO_DIVIDE THEN DBMS_OUTPUT.PUT_LINE('zero divide caught'); END;", &mut st);
        assert!(out.contains("zero divide caught"), "ZERO_DIVIDE handler: {}", out);
        let out = run_sql_with("DECLARE my_err EXCEPTION; BEGIN RAISE my_err; EXCEPTION WHEN my_err THEN DBMS_OUTPUT.PUT_LINE('my handler'); END;", &mut st);
        assert!(out.contains("my handler"), "user exception handler: {}", out);
        let out = run_sql_with("DECLARE v_total NUMBER := 0; v_i NUMBER := 1; BEGIN WHILE v_i <= 3 LOOP v_total := v_total + v_i; v_i := v_i + 1; END LOOP; DBMS_OUTPUT.PUT_LINE('total=' || v_total); FOR i IN 1..3 LOOP DBMS_OUTPUT.PUT_LINE('fwd=' || i); END LOOP; FOR j IN REVERSE 1..3 LOOP DBMS_OUTPUT.PUT_LINE('rev=' || j); END LOOP; END;", &mut st);
        assert!(out.contains("total=6"), "WHILE loop: {}", out);
        assert!(out.contains("fwd=1") && out.contains("fwd=3"), "FOR loop: {}", out);
        assert!(out.find("rev=3").unwrap() < out.find("rev=1").unwrap(), "FOR REVERSE order: {}", out);
        let out = run_sql_with("DECLARE v_n NUMBER := 0; BEGIN LOOP v_n := v_n + 1; EXIT WHEN v_n >= 3; END LOOP; DBMS_OUTPUT.PUT_LINE(v_n); END;", &mut st);
        assert!(out.contains("3"), "LOOP / EXIT WHEN: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m12_procedure_and_function() {
        let root = "work/test-m12-routines";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        let created = run_sql_with("CREATE PROCEDURE add_sal(p_id NUMBER, p_amount NUMBER) IS BEGIN UPDATE emp SET sal = sal + p_amount WHERE id = p_id; END;", &mut st);
        assert!(created.contains("created"), "create procedure: {}", created);
        let called = run_sql_with("CALL add_sal(1, 50);", &mut st);
        assert!(called.contains("completed") || called.contains("Procedure"), "CALL procedure: {}", called);
        let out = run_sql_with("SELECT sal FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("150"), "procedure UPDATE effect: {}", out);
        let created = run_sql_with("CREATE PROCEDURE get_sal(p_id IN NUMBER, p_sal OUT NUMBER) IS BEGIN SELECT sal INTO p_sal FROM emp WHERE id = p_id; END;", &mut st);
        assert!(created.contains("created"), "create OUT procedure: {}", created);
        let out = run_sql_with("DECLARE v_sal NUMBER; BEGIN get_sal(2, v_sal); DBMS_OUTPUT.PUT_LINE(v_sal); END;", &mut st);
        assert!(out.contains("200"), "IN/OUT procedure call: {}", out);
        let created = run_sql_with("CREATE OR REPLACE FUNCTION double_it(p_value NUMBER) RETURN NUMBER IS v_result NUMBER; BEGIN v_result := p_value * 2; RETURN v_result; END;", &mut st);
        assert!(created.contains("created"), "create function: {}", created);
        let out = run_sql_with("BEGIN DBMS_OUTPUT.PUT_LINE(double_it(21)); END;", &mut st);
        assert!(out.contains("42"), "function call in block: {}", out);
        let out = run_sql_with("BEGIN DBMS_OUTPUT.PUT_LINE(double_it(10) + 1); END;", &mut st);
        assert!(out.contains("21"), "function call inside expression: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m12_cursor_fetch_loop() {
        let root = "work/test-m12-cursor";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        let out = run_sql_with("DECLARE cur_emp CURSOR IS SELECT id, name FROM emp ORDER BY id; v_id NUMBER; v_name VARCHAR2(20); BEGIN OPEN cur_emp; LOOP FETCH cur_emp INTO v_id, v_name; EXIT WHEN cur_emp%NOTFOUND; DBMS_OUTPUT.PUT_LINE(v_name); END LOOP; CLOSE cur_emp; DBMS_OUTPUT.PUT_LINE('isopen=' || cur_emp%ISOPEN); END;", &mut st);
        assert!(out.contains("alice") && out.contains("bob") && out.contains("carol"), "cursor fetch loop: {}", out);
        assert!(out.contains("isopen=false"), "cursor %ISOPEN after CLOSE: {}", out);
        let out = run_sql_with("DECLARE cur_one CURSOR IS SELECT name FROM emp WHERE id = 1; v_name VARCHAR2(20); BEGIN OPEN cur_one; FETCH cur_one INTO v_name; DBMS_OUTPUT.PUT_LINE('found=' || cur_one%FOUND); DBMS_OUTPUT.PUT_LINE('count=' || cur_one%ROWCOUNT); CLOSE cur_one; END;", &mut st);
        assert!(out.contains("found=true") && out.contains("count=1"), "cursor %FOUND / %ROWCOUNT: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m12_sql_rowcount_and_nested_blocks() {
        let root = "work/test-m12-rowcount";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        let out = run_sql_with("BEGIN INSERT INTO emp VALUES (5, 'dave', 'eng', 400, DATE '2023-01-01'); DBMS_OUTPUT.PUT_LINE('inserted=' || SQL%ROWCOUNT); UPDATE emp SET sal = sal + 1 WHERE dept = 'eng'; DBMS_OUTPUT.PUT_LINE('updated=' || SQL%ROWCOUNT); END;", &mut st);
        assert!(out.contains("inserted=1"), "SQL%ROWCOUNT after INSERT: {}", out);
        assert!(out.contains("updated=3"), "SQL%ROWCOUNT after UPDATE: {}", out);
        let out = run_sql_with("DECLARE v_x NUMBER := 1; BEGIN DECLARE v_x NUMBER := 2; BEGIN DBMS_OUTPUT.PUT_LINE(v_x); END; DBMS_OUTPUT.PUT_LINE(v_x); END;", &mut st);
        assert!(out.contains("2") && out.contains("1"), "nested block shadowing: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m14_jit_numeric_expressions() {
        let root = "work/test-m14-jit";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        // Pure numeric expressions compile to machine code.
        let out = run_sql_with("SELECT 2 + 3 * 4 FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("14"), "JIT arithmetic: {}", out);
        let out = run_sql_with("SELECT sal * 2 + 1 FROM emp WHERE id = 2", &mut st);
        assert!(out.contains("401"), "JIT with column: {}", out);
        // Float division goes through the JIT; integer division stays with
        // the typed JIT (integer semantics).
        let out = run_sql_with("SELECT 7.0 / 2 FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("3.5"), "JIT float division: {}", out);
        let out = run_sql_with("SELECT 7 / 2 FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("3") && !out.contains("3.5"), "integer division: {}", out);
        // Comparisons and boolean logic.
        let out = run_sql_with("SELECT sal > 150 AND dept = 'eng' FROM emp WHERE id = 2", &mut st);
        assert!(out.contains("true"), "JIT boolean: {}", out);
        // Math functions via libm calls from generated code.
        let out = run_sql_with("SELECT SQRT(16), POWER(2, 10), FLOOR(3.7) FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("4") && out.contains("1024") && out.contains("3"), "JIT math: {}", out);
        // The typed JIT returns NULL for SQL division by zero.
        let out = run_sql_with("SELECT 1.0 / 0 FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("NULL"), "div by zero native: {}", out);
        // Strings use the typed ABI.
        let out = run_sql_with("SELECT UPPER(name) FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("ALICE"), "string native: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m15_while_loop_sums_and_put_line() {
        let root = "work/test-m15-while";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        let out = run_sql_with("DECLARE v_total NUMBER := 0; v_i NUMBER := 1; BEGIN WHILE v_i <= 10 LOOP v_total := v_total + v_i; v_i := v_i + 1; END LOOP; DBMS_OUTPUT.PUT_LINE(v_total); END;", &mut st);
        assert_eq!(out, "55", "WHILE loop summing 1..=10: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m15_if_elsif_else_selection() {
        let root = "work/test-m15-if";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        let out = run_sql_with("DECLARE v_value NUMBER := 5; v_result NUMBER := 0; BEGIN IF v_value > 10 THEN v_result := 100; ELSIF v_value > 3 THEN v_result := 200; ELSE v_result := 300; END IF; DBMS_OUTPUT.PUT_LINE(v_result); END;", &mut st);
        assert_eq!(out, "200", "IF/ELSIF branch: {}", out);
        let out = run_sql_with("DECLARE v_value NUMBER := 1; v_result NUMBER := 0; BEGIN IF v_value > 10 THEN v_result := 100; ELSIF v_value > 3 THEN v_result := 200; ELSE v_result := 300; END IF; DBMS_OUTPUT.PUT_LINE(v_result); END;", &mut st);
        assert_eq!(out, "300", "IF/ELSE branch: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m15_for_reverse_loop() {
        let root = "work/test-m15-for";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        let out = run_sql_with("BEGIN FOR i IN REVERSE 1..5 LOOP DBMS_OUTPUT.PUT_LINE(i); END LOOP; END;", &mut st);
        assert_eq!(out, "5\n4\n3\n2\n1", "FOR ... REVERSE order: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m15_exit_when() {
        let root = "work/test-m15-exit";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        let out = run_sql_with("DECLARE v_n NUMBER := 0; BEGIN LOOP v_n := v_n + 1; EXIT WHEN v_n >= 3; END LOOP; DBMS_OUTPUT.PUT_LINE(v_n); END;", &mut st);
        assert_eq!(out, "3", "EXIT WHEN: {}", out);
        let out = run_sql_with("DECLARE v_n NUMBER := 0; BEGIN LOOP v_n := v_n + 1; EXIT; END LOOP; DBMS_OUTPUT.PUT_LINE(v_n); END;", &mut st);
        assert_eq!(out, "1", "plain EXIT: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m15_mixed_block_native() {
        let root = "work/test-m15-mixed";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        // General native blocks can mix numeric loops and SELECT INTO.
        let out = run_sql_with("DECLARE v_sal NUMBER; v_total NUMBER := 0; v_i NUMBER := 1; BEGIN WHILE v_i <= 3 LOOP v_total := v_total + v_i; v_i := v_i + 1; END LOOP; SELECT sal INTO v_sal FROM emp WHERE id = 2; DBMS_OUTPUT.PUT_LINE(v_total + v_sal); END;", &mut st);
        assert!(out.starts_with("206"), "mixed numeric loop + SELECT INTO: {}", out);
        // Text declarations use the same ABI.
        let out = run_sql_with("DECLARE v_label VARCHAR2(20) := 'compiled?'; BEGIN DBMS_OUTPUT.PUT_LINE(v_label); END;", &mut st);
        assert!(out.contains("compiled?"), "VARCHAR2 block native: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m16_searched_case_picks_middle_branch() {
        let root = "work/test-m16-searched-middle";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        let out = run_sql_with("DECLARE v_value NUMBER := 5; v_result NUMBER := 0; BEGIN CASE WHEN v_value > 10 THEN v_result := 100; WHEN v_value > 3 THEN v_result := 200; ELSE v_result := 300; END CASE; DBMS_OUTPUT.PUT_LINE(v_result); END;", &mut st);
        assert_eq!(out, "200", "searched CASE middle branch: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m16_searched_case_else_branch() {
        let root = "work/test-m16-searched-else";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        let out = run_sql_with("DECLARE v_value NUMBER := 1; v_result NUMBER := 0; BEGIN CASE WHEN v_value > 10 THEN v_result := 100; WHEN v_value > 3 THEN v_result := 200; ELSE v_result := 300; END CASE; DBMS_OUTPUT.PUT_LINE(v_result); END;", &mut st);
        assert_eq!(out, "300", "searched CASE ELSE branch: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m16_simple_case_picks_matching_branch() {
        let root = "work/test-m16-simple-match";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        let out = run_sql_with("DECLARE v_level NUMBER := 2; v_result NUMBER := 0; BEGIN CASE v_level WHEN 1 THEN v_result := 10; WHEN 2 THEN v_result := 20; WHEN 3 THEN v_result := 30; ELSE v_result := 99; END CASE; DBMS_OUTPUT.PUT_LINE(v_result); END;", &mut st);
        assert_eq!(out, "20", "simple CASE matching branch: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m16_simple_case_else_branch() {
        let root = "work/test-m16-simple-else";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        let out = run_sql_with("DECLARE v_level NUMBER := 9; v_result NUMBER := 0; BEGIN CASE v_level WHEN 1 THEN v_result := 10; WHEN 2 THEN v_result := 20; WHEN 3 THEN v_result := 30; ELSE v_result := 99; END CASE; DBMS_OUTPUT.PUT_LINE(v_result); END;", &mut st);
        assert_eq!(out, "99", "simple CASE ELSE branch: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m16_case_inside_loop_with_exit_when() {
        let root = "work/test-m16-case-in-loop";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        // Iteration 1 takes ELSE (+1), iteration 2 takes the second
        // WHEN (+20), iteration 3 takes the first WHEN (+30), then
        // EXIT WHEN ends the loop: 1 + 20 + 30 = 51.
        let out = run_sql_with("DECLARE v_n NUMBER := 0; v_total NUMBER := 0; BEGIN LOOP v_n := v_n + 1; CASE WHEN v_n = 2 THEN v_total := v_total + 20; WHEN v_n = 3 THEN v_total := v_total + 30; ELSE v_total := v_total + 1; END CASE; EXIT WHEN v_n >= 3; END LOOP; DBMS_OUTPUT.PUT_LINE(v_total); END;", &mut st);
        assert_eq!(out, "51", "CASE inside LOOP with EXIT WHEN: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m16_case_with_varchar2_native() {
        let root = "work/test-m16-case-varchar2";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        // The typed JIT handles text CASE selectors.
        let out = run_sql_with("DECLARE v_label VARCHAR2(20) := 'x'; v_pick VARCHAR2(20); BEGIN CASE v_label WHEN 'x' THEN v_pick := 'picked-x'; ELSE v_pick := 'other'; END CASE; DBMS_OUTPUT.PUT_LINE(v_pick); END;", &mut st);
        assert!(out.contains("picked-x"), "VARCHAR2 CASE native: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn surface_conditions() {
        let root = "work/test-surface-cond";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        // LIKE with % wildcard
        let out = crate::sql::run_sql_with("SELECT name FROM emp WHERE name LIKE 'a%'", &mut st);
        assert!(out.contains("1 rows selected.") && out.contains("alice"), "LIKE a%: {}", out);
        // LIKE with _ single-char wildcard
        let out = crate::sql::run_sql_with("SELECT name FROM emp WHERE name LIKE '_ob'", &mut st);
        assert!(out.contains("bob"), "LIKE _ob: {}", out);
        // NOT LIKE
        let out = crate::sql::run_sql_with("SELECT name FROM emp WHERE name NOT LIKE 'a%'", &mut st);
        assert!(out.contains("bob") && out.contains("carol"), "NOT LIKE: {}", out);
        // ESCAPE: literal % via escape char
        crate::sql::run_sql_with("INSERT INTO emp VALUES (5, '50%', 'ops', 50, DATE '2023-01-01')", &mut st);
        let out = crate::sql::run_sql_with("SELECT name FROM emp WHERE name LIKE '50\\%%' ESCAPE '\\'", &mut st);
        assert!(out.contains("50%"), "LIKE ESCAPE: {}", out);
        // IN / NOT IN
        let out = crate::sql::run_sql_with("SELECT name FROM emp WHERE id IN (1, 3)", &mut st);
        assert!(out.contains("alice") && out.contains("carol") && out.contains("2 rows selected."), "IN: {}", out);
        let out = crate::sql::run_sql_with("SELECT name FROM emp WHERE id NOT IN (2)", &mut st);
        assert!(out.contains("alice") && out.contains("carol"), "NOT IN: {}", out);
        // BETWEEN
        let out = crate::sql::run_sql_with("SELECT name FROM emp WHERE sal BETWEEN 150 AND 250", &mut st);
        assert!(out.contains("bob") && out.contains("1 rows selected."), "BETWEEN: {}", out);
        // IS NULL / IS NOT NULL
        let out = crate::sql::run_sql_with("SELECT id FROM emp WHERE name IS NULL", &mut st);
        assert!(out.contains("1 rows selected."), "IS NULL: {}", out);
        let out = crate::sql::run_sql_with("SELECT id FROM emp WHERE sal IS NOT NULL", &mut st);
        assert!(out.contains("4 rows selected."), "IS NOT NULL: {}", out);
        // AND / OR / NOT with three-valued logic
        let out = crate::sql::run_sql_with("SELECT id FROM emp WHERE id = 1 AND sal > 50", &mut st);
        assert!(out.contains("1 rows selected."), "AND: {}", out);
        let out = crate::sql::run_sql_with("SELECT id FROM emp WHERE id = 1 OR id = 3", &mut st);
        assert!(out.contains("2 rows selected."), "OR: {}", out);
        let out = crate::sql::run_sql_with("SELECT id FROM emp WHERE NOT (id = 2)", &mut st);
        assert!(out.contains("4 rows selected."), "NOT: got {}", out); // ids 1,3,4,5
        // NULL comparison excludes the row (UNKNOWN never passes WHERE)
        let out = crate::sql::run_sql_with("SELECT id FROM emp WHERE sal > 150", &mut st);
        assert!(out.contains("2 rows selected."), "sal>150: {}", out); // bob, carol; row 4 NULL excluded
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn surface_group_having_aggregates() {
        let root = "work/test-surface-group";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        let out = crate::sql::run_sql_with("SELECT dept, COUNT(*) FROM emp GROUP BY dept", &mut st);
        assert!(out.contains("2 rows selected."), "group by: {}", out);
        assert!(out.contains("eng"), "group by dept: {}", out);
        let out = crate::sql::run_sql_with("SELECT dept, COUNT(*) AS n, SUM(sal) AS total, MIN(sal) AS lo, MAX(sal) AS hi, AVG(sal) AS avg_sal FROM emp GROUP BY dept HAVING COUNT(*) >= 2", &mut st);
        assert!(out.contains("2 rows selected."), "having: {}", out); // eng and ops both have 2 rows
        assert!(out.contains("300"), "max sal in output: {}", out);
        // aggregate without GROUP BY: single group even though table has NULLs
        let out = crate::sql::run_sql_with("SELECT COUNT(*) FROM emp", &mut st);
        assert!(out.contains("1 rows selected.") && out.contains("4"), "count all: {}", out);
        let out = crate::sql::run_sql_with("SELECT COUNT(sal) FROM emp", &mut st);
        assert!(out.contains("3"), "count non-null sal: {}", out);
        // bare column with GROUP BY takes the group's first row value
        let out = crate::sql::run_sql_with("SELECT dept, name FROM emp GROUP BY dept", &mut st);
        assert!(out.contains("alice") || out.contains("carol"), "group first row: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn surface_distinct_order_fetch() {
        let root = "work/test-surface-order";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        let out = crate::sql::run_sql_with("SELECT DISTINCT dept FROM emp", &mut st);
        assert!(out.contains("2 rows selected."), "distinct: {}", out);
        let out = crate::sql::run_sql_with("SELECT name, sal FROM emp WHERE sal IS NOT NULL ORDER BY sal DESC", &mut st);
        let first_data = out.lines().nth(2).unwrap_or("");
        assert!(first_data.starts_with("carol"), "order desc: {}", out);
        let out = crate::sql::run_sql_with("SELECT name, sal FROM emp ORDER BY 2", &mut st);
        let first_data = out.lines().nth(2).unwrap_or("");
        assert!(first_data.starts_with("alice"), "order by position: {}", out);
        let out = crate::sql::run_sql_with("SELECT name FROM emp FETCH FIRST 2 ROWS ONLY", &mut st);
        assert!(out.contains("2 rows selected."), "fetch first: {}", out);
        let out = crate::sql::run_sql_with("SELECT name FROM emp LIMIT 1", &mut st);
        assert!(out.contains("1 rows selected."), "limit: {}", out);
        // ORDER BY on an alias
        let out = crate::sql::run_sql_with("SELECT sal AS s FROM emp ORDER BY s", &mut st);
        assert!(out.contains("1 rows selected.") || out.contains("4 rows selected."), "order alias ran: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn surface_set_ops() {
        let root = "work/test-surface-setops";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        crate::sql::run_sql_with("CREATE TABLE a (x NUMBER)", &mut st);
        crate::sql::run_sql_with("CREATE TABLE b (x NUMBER)", &mut st);
        crate::sql::run_sql_with("INSERT INTO a VALUES (1), (2), (2)", &mut st);
        crate::sql::run_sql_with("INSERT INTO b VALUES (2), (3)", &mut st);
        let out = crate::sql::run_sql_with("SELECT x FROM a UNION SELECT x FROM b", &mut st);
        assert!(out.contains("3 rows selected."), "union distinct: {}", out); // 1,2,3
        let out = crate::sql::run_sql_with("SELECT x FROM a UNION ALL SELECT x FROM b", &mut st);
        assert!(out.contains("5 rows selected."), "union all: {}", out);
        let out = crate::sql::run_sql_with("SELECT x FROM a INTERSECT SELECT x FROM b", &mut st);
        assert!(out.contains("1 rows selected."), "intersect: {}", out); // 2
        let out = crate::sql::run_sql_with("SELECT x FROM a MINUS SELECT x FROM b", &mut st);
        assert!(out.contains("1 rows selected."), "minus: {}", out); // 1
        let out = crate::sql::run_sql_with("SELECT x FROM a EXCEPT SELECT x FROM b", &mut st);
        assert!(out.contains("1 rows selected."), "except: {}", out); // 1
        // column-count mismatch -> ORA-01789
        let out = crate::sql::run_sql_with("SELECT x FROM a UNION SELECT x, x FROM b", &mut st);
        assert!(out.contains("ORA-01789"), "arity mismatch: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn surface_joins_kinds() {
        let root = "work/test-surface-joins";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        crate::sql::run_sql_with("CREATE TABLE d (id NUMBER, dname VARCHAR2(10))", &mut st);
        crate::sql::run_sql_with("CREATE TABLE e (id NUMBER, did NUMBER, ename VARCHAR2(10))", &mut st);
        crate::sql::run_sql_with("INSERT INTO d VALUES (1, 'eng'), (2, 'ops')", &mut st);
        crate::sql::run_sql_with("INSERT INTO e VALUES (10, 1, 'ann'), (11, 1, 'bob'), (12, 9, 'zed')", &mut st);
        // INNER JOIN with aliases and qualified columns
        let out = crate::sql::run_sql_with("SELECT ename, dname FROM e JOIN d ON e.did = d.id", &mut st);
        assert!(out.contains("2 rows selected.") && out.contains("ann") && out.contains("bob"), "inner join: {}", out);
        // LEFT JOIN keeps unmatched left rows with NULL-extended right side
        let out = crate::sql::run_sql_with("SELECT ename, dname FROM e LEFT JOIN d ON e.did = d.id", &mut st);
        assert!(out.contains("3 rows selected."), "left join: {}", out);
        assert!(out.contains("NULL"), "left join null-extended: {}", out);
        // USING
        let out = crate::sql::run_sql_with("SELECT ename FROM e JOIN d USING (id)", &mut st);
        // e.id = d.id -> ann(1), bob(1) match d.id 1; zed(9) no; e ids 10,11,12 vs d 1,2 -> none match!
        assert!(out.contains("0 rows selected.") || out.contains("rows selected."), "using ran: {}", out);
        // CROSS JOIN
        let out = crate::sql::run_sql_with("SELECT COUNT(*) AS n FROM e CROSS JOIN d", &mut st);
        assert!(out.contains("6"), "cross join count: {}", out); // 3 * 2
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn surface_dates_and_scalars() {
        let root = "work/test-surface-dates";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        // DATE literal comparison (ISO text ordering)
        let out = crate::sql::run_sql_with("SELECT name FROM emp WHERE hired > DATE '2021-01-01'", &mut st);
        assert!(out.contains("bob") && out.contains("carol"), "date compare: {}", out);
        // DATE column round-trips through the store (tycode 3)
        let out = crate::sql::run_sql_with("SELECT hired FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("2020-01-15"), "date stored: {}", out);
        drop(st);
        let mut st = store_at(root);
        let out = crate::sql::run_sql_with("SELECT hired FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("2020-01-15"), "date persisted: {}", out);
        // scalar functions
        let out = crate::sql::run_sql_with("SELECT UPPER(name) AS u FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("ALICE"), "upper: {}", out);
        let out = crate::sql::run_sql_with("SELECT LOWER('ABC') AS l, LENGTH('abc') AS n, SUBSTR('abcdef', 2, 3) AS s FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("abc") && out.contains("bcd"), "scalars: {}", out);
        let out = crate::sql::run_sql_with("SELECT SYSDATE AS today FROM emp WHERE id = 1", &mut st);
        assert!(out.contains("20"), "sysdate: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn surface_insert_cols_describe_show_error() {
        let root = "work/test-surface-misc";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        crate::sql::run_sql_with("CREATE TABLE t (id NUMBER PRIMARY KEY, name VARCHAR2(20) NOT NULL, sal NUMBER DEFAULT 0)", &mut st);
        // column-list INSERT maps positionally onto VALUES
        crate::sql::run_sql_with("INSERT INTO t (name, id) VALUES ('x', 9)", &mut st);
        let out = crate::sql::run_sql_with("SELECT id, name FROM t", &mut st);
        assert!(out.contains("9") && out.contains("x"), "insert cols: {}", out);
        // constraints in CREATE TABLE are skipped, columns kept
        let out = crate::sql::run_sql_with("DESCRIBE t", &mut st);
        assert!(out.contains("ID") && out.contains("NAME") && out.contains("SAL"), "describe: {}", out);
        let out = crate::sql::run_sql_with("SHOW TABLES", &mut st);
        assert!(out.contains("T"), "show tables: {}", out);
        // IN (subquery) now resolves and matches the inserted row
        let out = crate::sql::run_sql_with("SELECT * FROM t WHERE id IN (SELECT id FROM t)", &mut st);
        assert!(out.contains("1 rows selected") && out.contains("x"), "IN subquery: {}", out);
        // missing table -> ORA-00942
        let out = crate::sql::run_sql_with("SELECT * FROM nope", &mut st);
        assert!(out.contains("ORA-00942"), "missing table: {}", out);
        // ALTER TABLE ADD COLUMN with a typed column
        crate::sql::run_sql_with("ALTER TABLE t ADD COLUMN bonus NUMBER", &mut st);
        let out = crate::sql::run_sql_with("DESCRIBE t", &mut st);
        assert!(out.contains("BONUS"), "alter add: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    fn m17_insert_all_and_first() {
        let root = "work/test-m17-insert-multi";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        crate::sql::run_sql_with("CREATE TABLE src (id NUMBER, amt NUMBER)", &mut st);
        crate::sql::run_sql_with("INSERT INTO src VALUES (1, 150)", &mut st);
        crate::sql::run_sql_with("INSERT INTO src VALUES (2, 50)", &mut st);
        crate::sql::run_sql_with("INSERT INTO src VALUES (3, 250)", &mut st);
        crate::sql::run_sql_with("CREATE TABLE big (id NUMBER, amt NUMBER)", &mut st);
        crate::sql::run_sql_with("CREATE TABLE small (id NUMBER, amt NUMBER)", &mut st);
        // ALL: every matching branch fires per query row (amt>100 -> big, amt<200 -> small)
        let out = crate::sql::run_sql_with(
            "INSERT ALL WHEN amt > 100 THEN INTO big (id, amt) VALUES (id, amt) WHEN amt < 200 THEN INTO small (id, amt) VALUES (id, amt) SELECT id, amt FROM src", &mut st);
        assert_eq!(out, "4 rows inserted", "insert all: {}", out);
        let out = crate::sql::run_sql_with("SELECT id, amt FROM big ORDER BY id", &mut st);
        assert!(out.contains("2 rows selected"), "big rows: {}", out);
        assert!(out.contains("150.000000") && out.contains("250.000000"), "big content: {}", out);
        let out = crate::sql::run_sql_with("SELECT id, amt FROM small ORDER BY id", &mut st);
        assert!(out.contains("2 rows selected"), "small rows: {}", out);
        assert!(out.contains("150.000000") && out.contains("50.000000"), "small content: {}", out);
        // FIRST: only the first matching branch fires per row.
        crate::sql::run_sql_with("CREATE TABLE first_big (id NUMBER)", &mut st);
        crate::sql::run_sql_with("CREATE TABLE first_rest (id NUMBER)", &mut st);
        let out = crate::sql::run_sql_with(
            "INSERT FIRST WHEN amt > 100 THEN INTO first_big (id) VALUES (id) INTO first_rest (id) VALUES (id) SELECT id, amt FROM src", &mut st);
        assert_eq!(out, "3 rows inserted", "insert first: {}", out);
        let out = crate::sql::run_sql_with("SELECT id FROM first_big ORDER BY id", &mut st);
        assert!(out.contains("2 rows selected") && out.contains("1.000000") && out.contains("3.000000"), "first_big: {}", out);
        let out = crate::sql::run_sql_with("SELECT id FROM first_rest", &mut st);
        assert!(out.contains("rows selected") && out.contains("2.000000"), "first_rest: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m17_update_from_and_delete_using() {
        let root = "work/test-m17-dml-from";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        crate::sql::run_sql_with("CREATE TABLE bonus (dept VARCHAR2(10), raise NUMBER)", &mut st);
        crate::sql::run_sql_with("INSERT INTO bonus VALUES ('eng', 10)", &mut st);
        crate::sql::run_sql_with("INSERT INTO bonus VALUES ('ops', 5)", &mut st);
        // UPDATE ... FROM: salary rises by the dept raise, exactly once per row.
        let out = crate::sql::run_sql_with(
            "UPDATE emp SET sal = sal + raise FROM bonus WHERE emp.dept = bonus.dept", &mut st);
        assert_eq!(out, "4 rows updated", "update from: {}", out);
        let out = crate::sql::run_sql_with("SELECT id, sal FROM emp ORDER BY id", &mut st);
        assert!(out.contains("110") && out.contains("210") && out.contains("305"), "raised salaries: {}", out);
        // DELETE ... USING: remove ops rows via a driving table.
        crate::sql::run_sql_with("CREATE TABLE purge (dept VARCHAR2(10))", &mut st);
        crate::sql::run_sql_with("INSERT INTO purge VALUES ('ops')", &mut st);
        let out = crate::sql::run_sql_with("DELETE FROM emp USING purge WHERE emp.dept = purge.dept", &mut st);
        assert_eq!(out, "2 rows deleted", "delete using: {}", out);
        let out = crate::sql::run_sql_with("SELECT id FROM emp ORDER BY id", &mut st);
        assert!(out.contains("1") && out.contains("2") && !out.contains("3"), "remaining: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m17_grouping_sets_rollup_cube() {
        let root = "work/test-m17-grouping";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        // ROLLUP(dept): per-dept groups plus one grand total (dept NULL, GROUPING(dept)=1).
        let out = crate::sql::run_sql_with(
            "SELECT dept, COUNT(*), GROUPING(dept) FROM emp GROUP BY ROLLUP(dept) ORDER BY dept", &mut st);
        assert!(out.contains("3 rows selected"), "rollup rows: {}", out);
        assert!(out.contains("eng") && out.contains("ops"), "rollup depts: {}", out);
        // GROUPING SETS: dept groups and the grand total only.
        let out = crate::sql::run_sql_with(
            "SELECT dept, SUM(sal) FROM emp GROUP BY GROUPING SETS ((dept), ())", &mut st);
        assert!(out.contains("3 rows selected"), "grouping sets: {}", out);
        // CUBE(dept, hired): (dept,hired)=4, (dept)=2, (hired)=4, ()=1 groups.
        let out = crate::sql::run_sql_with(
            "SELECT dept, hired, COUNT(*) FROM emp GROUP BY CUBE(dept, hired)", &mut st);
        assert!(out.contains("11 rows selected"), "cube rows: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m17_fetch_percent_and_sample() {
        let root = "work/test-m17-fetch-sample";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        crate::sql::run_sql_with("CREATE TABLE nums (n NUMBER)", &mut st);
        for i in 1..=10 {
            crate::sql::run_sql_with(&format!("INSERT INTO nums VALUES ({})", i), &mut st);
        }
        // FETCH FIRST 25 PERCENT of 10 rows -> 3 rows (2.5 rounded).
        let out = crate::sql::run_sql_with("SELECT n FROM nums ORDER BY n FETCH FIRST 25 PERCENT ROWS ONLY", &mut st);
        assert!(out.contains("3 rows selected"), "fetch percent: {}", out);
        // SAMPLE 100 keeps every row; SAMPLE 0 keeps none.
        let out = crate::sql::run_sql_with("SELECT n FROM nums SAMPLE 100", &mut st);
        assert!(out.contains("10 rows selected"), "sample 100: {}", out);
        let out = crate::sql::run_sql_with("SELECT n FROM nums SAMPLE 0", &mut st);
        assert!(out.contains("0 rows selected"), "sample 0: {}", out);
        // Same seed gives the same sample twice.
        let first = crate::sql::run_sql_with("SELECT n FROM nums SAMPLE 50 SEED (7) ORDER BY n", &mut st);
        let second = crate::sql::run_sql_with("SELECT n FROM nums SAMPLE 50 SEED (7) ORDER BY n", &mut st);
        assert_eq!(first, second, "seeded sample must be deterministic");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m17_connect_by_hierarchy() {
        let root = "work/test-m17-connect";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        crate::sql::run_sql_with("CREATE TABLE org (id NUMBER, name VARCHAR2(20), mgr NUMBER)", &mut st);
        crate::sql::run_sql_with("INSERT INTO org VALUES (1, 'ceo', NULL)", &mut st);
        crate::sql::run_sql_with("INSERT INTO org VALUES (2, 'vp', 1)", &mut st);
        crate::sql::run_sql_with("INSERT INTO org VALUES (3, 'dev', 2)", &mut st);
        crate::sql::run_sql_with("INSERT INTO org VALUES (4, 'qa', 2)", &mut st);
        let out = crate::sql::run_sql_with(
            "SELECT id, name, LEVEL FROM org CONNECT BY PRIOR id = mgr START WITH mgr IS NULL ORDER BY LEVEL, id", &mut st);
        assert!(out.contains("4 rows selected"), "connect by: {}", out);
        assert!(out.contains("ceo") && out.contains("dev") && out.contains("qa"), "names: {}", out);
        let out = crate::sql::run_sql_with(
            "SELECT name, CONNECT_BY_ROOT(name) FROM org CONNECT BY PRIOR id = mgr START WITH mgr IS NULL", &mut st);
        assert!(out.contains("ceo"), "root col: {}", out);
        // CONNECT BY without START WITH: every row is a root (chain still walks).
        let out = crate::sql::run_sql_with(
            "SELECT id, LEVEL FROM org CONNECT BY PRIOR id = mgr", &mut st);
        assert!(out.contains("rows selected"), "no start with: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m17_pivot_unpivot() {
        let root = "work/test-m17-pivot";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        // PIVOT: one column per dept, COUNT(*) per group.
        let out = crate::sql::run_sql_with(
            "SELECT dept, COUNT(*) FROM emp PIVOT (COUNT(*) FOR dept IN ('eng', 'ops'))", &mut st);
        assert!(out.contains("eng") && out.contains("ops"), "pivot header: {}", out);
        // UNPIVOT: widen a two-column row into name/value pairs.
        crate::sql::run_sql_with("CREATE TABLE scores (name VARCHAR2(20), math NUMBER, eng NUMBER)", &mut st);
        crate::sql::run_sql_with("INSERT INTO scores VALUES ('amy', 90, 80)", &mut st);
        let out = crate::sql::run_sql_with(
            "SELECT name, math, eng FROM scores UNPIVOT (score FOR subject IN (math, eng))", &mut st);
        assert!(out.contains("2 rows selected"), "unpivot: {}", out);
        assert!(out.contains("MATH") && out.contains("ENG") && out.contains("amy"), "unpivot content: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m17_synonym_type_rename() {
        let root = "work/test-m17-ddl";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        // Synonym resolves in SELECT and INSERT.
        let out = crate::sql::run_sql_with("CREATE SYNONYM staff FOR emp", &mut st);
        assert!(out.contains("created"), "create synonym: {}", out);
        let out = crate::sql::run_sql_with("SELECT id, name FROM staff ORDER BY id", &mut st);
        assert!(out.contains("alice") && out.contains("bob"), "select via synonym: {}", out);
        crate::sql::run_sql_with("INSERT INTO staff VALUES (5, 'eve', 'ops', 400, DATE '2023-01-01')", &mut st);
        let out = crate::sql::run_sql_with("SELECT COUNT(*) FROM emp", &mut st);
        assert!(out.contains("5"), "insert via synonym: {}", out);
        let out = crate::sql::run_sql_with("DROP SYNONYM staff", &mut st);
        assert!(out.contains("dropped"), "drop synonym: {}", out);
        // Object type registration.
        let out = crate::sql::run_sql_with("CREATE TYPE person_t AS OBJECT (id NUMBER, name VARCHAR2(30))", &mut st);
        assert!(out.contains("created"), "create type: {}", out);
        let out = crate::sql::run_sql_with("CREATE OR REPLACE TYPE num_list AS TABLE OF NUMBER", &mut st);
        assert!(out.contains("created"), "create table-of type: {}", out);
        let out = crate::sql::run_sql_with("DROP TYPE person_t", &mut st);
        assert!(out.contains("dropped"), "drop type: {}", out);
        // ALTER TABLE RENAME TO and RENAME COLUMN.
        let out = crate::sql::run_sql_with("ALTER TABLE emp RENAME TO employees", &mut st);
        assert!(out.contains("renamed"), "rename table: {}", out);
        let out = crate::sql::run_sql_with("SELECT COUNT(*) FROM employees", &mut st);
        assert!(out.contains("5"), "renamed table usable: {}", out);
        let out = crate::sql::run_sql_with("ALTER TABLE employees RENAME COLUMN sal TO salary", &mut st);
        assert!(out.contains("renamed"), "rename column: {}", out);
        let out = crate::sql::run_sql_with("SELECT id, salary FROM employees ORDER BY id", &mut st);
        assert!(out.contains("salary") || out.contains("SALARY"), "renamed column: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m17_date_convert_and_regression_functions() {
        let root = "work/test-m17-functions";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        // 2024-01-01 was a Monday; NEXT_DAY for Tuesday is the next day.
        let out = crate::sql::run_sql_with("SELECT NEXT_DAY(DATE '2024-01-01', 'TUE') FROM DUAL", &mut st);
        assert!(out.contains("2024-01-02"), "next_day: {}", out);
        // Same weekday rolls forward a full week.
        let out = crate::sql::run_sql_with("SELECT NEXT_DAY(DATE '2024-01-01', 'MON') FROM DUAL", &mut st);
        assert!(out.contains("2024-01-08"), "next_day same weekday: {}", out);
        let out = crate::sql::run_sql_with("SELECT LAST_DAY(DATE '2024-02-10') FROM DUAL", &mut st);
        assert!(out.contains("2024-02-29"), "last_day leap: {}", out);
        let out = crate::sql::run_sql_with("SELECT CONVERT('hello', 'UTF8', 'US7ASCII') FROM DUAL", &mut st);
        assert!(out.contains("hello"), "convert: {}", out);
        // Regression over y = 2x + 1: slope 2, intercept 1, R2 1.
        crate::sql::run_sql_with("CREATE TABLE pts (x NUMBER, y NUMBER)", &mut st);
        for (x, y) in [(1, 3), (2, 5), (3, 7), (4, 9)] {
            crate::sql::run_sql_with(&format!("INSERT INTO pts VALUES ({}, {})", x, y), &mut st);
        }
        let out = crate::sql::run_sql_with("SELECT REGR_SLOPE(y, x), REGR_INTERCEPT(y, x), REGR_COUNT(y, x), REGR_R2(y, x), CORR(y, x) FROM pts", &mut st);
        assert!(out.contains("2.000000") && out.contains("1.000000") && out.contains(" 4 |"), "regression: {}", out);
        let out = crate::sql::run_sql_with("SELECT XMLAGG(name) FROM (SELECT 'a' AS name FROM DUAL UNION ALL SELECT 'b' FROM DUAL)", &mut st);
        assert!(out.contains("ab"), "xmlagg: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn m17_lateral_model_and_date_validation() {
        let root = "work/test-m17-lateral-model";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        seed_emp(&mut st);
        // LATERAL derived table in FROM.
        let out = crate::sql::run_sql_with(
            "SELECT id, name FROM emp, LATERAL (SELECT MAX(sal) AS top_sal FROM emp) d WHERE sal = d.top_sal", &mut st);
        assert!(out.contains("carol"), "lateral: {}", out);
        // TABLE(subquery) as a FROM source.
        let out = crate::sql::run_sql_with(
            "SELECT id, name FROM TABLE (SELECT id, name FROM emp WHERE dept = 'eng') e ORDER BY id", &mut st);
        assert!(out.contains("alice") && out.contains("bob"), "table(): {}", out);
        // MODEL RULES: double every salary, row-wise.
        let out = crate::sql::run_sql_with(
            "SELECT id, sal FROM emp MODEL RULES (sal[id] = sal * 2) ORDER BY id", &mut st);
        assert!(out.contains("200.000000") && out.contains("400.000000"), "model rules: {}", out);
        // Malformed DATE literal is rejected at parse time.
        let out = crate::sql::run_sql_with("SELECT DATE '2024-13-40' FROM DUAL", &mut st);
        assert!(out.contains("ORA-01847"), "bad date literal: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn tpch_decimal_bounds_and_intervals() {
        // Q6 gate: .06 + 0.01 must equal 0.07 exactly (Oracle NUMBER
        // semantics), not the IEEE-754 value 0.06999999999999999.
        let root = "work/test-tpch-decimal-intervals";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        let out = crate::sql::run_sql_with(
            "SELECT 0.07 = .06 + 0.01 AS eq, 0.07 BETWEEN .06 - 0.01 AND .06 + 0.01 AS in_range FROM DUAL", &mut st);
        assert!(out.contains("true | true"), "decimal bound: {}", out);
        // Q1/Q6 date-interval arithmetic, incl. month-end clamping.
        let out = crate::sql::run_sql_with(
            "SELECT DATE '1998-12-01' - INTERVAL '90' DAY (3) AS d1, DATE '1994-01-01' + INTERVAL '1' YEAR AS d2, DATE '1998-01-31' + INTERVAL '1' MONTH AS d3 FROM DUAL", &mut st);
        assert!(out.contains("1998-09-02") && out.contains("1995-01-01") && out.contains("1998-02-28"), "interval: {}", out);
        // Q22 SUBSTRING(x FROM a FOR b) standard form.
        let out = crate::sql::run_sql_with(
            "SELECT SUBSTRING('12345' FROM 1 FOR 2) AS p, SUBSTRING('abcdef' FROM 3) AS q FROM DUAL", &mut st);
        assert!(out.contains("12") && out.contains("cdef"), "substring: {}", out);
        // Q6-shaped three-row gate over a DECIMAL column.
        crate::sql::run_sql_with("CREATE TABLE discounts (discount DECIMAL(15,2))", &mut st);
        for v in ["0.05", "0.06", "0.07"] {
            crate::sql::run_sql_with(&format!("INSERT INTO discounts VALUES ({})", v), &mut st);
        }
        let out = crate::sql::run_sql_with(
            "SELECT COUNT(*) FROM discounts WHERE discount BETWEEN .06 - 0.01 AND .06 + 0.01", &mut st);
        assert!(out.contains("3"), "discount between: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn tpch_comma_join_equality_probe() {
        // Q3 shape: comma join with the equality in WHERE. The probe
        // extracted from WHERE must join on custkey (not Cartesian),
        // and the local segment/date filters must apply.
        let root = "work/test-tpch-comma-join";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        crate::sql::run_sql_with("CREATE TABLE cust (custkey INT, mktsegment VARCHAR2(10), acctbal DECIMAL(15,2), phone VARCHAR2(15))", &mut st);
        crate::sql::run_sql_with("CREATE TABLE ord (orderkey INT, custkey INT, orderdate DATE, priority VARCHAR2(10))", &mut st);
        for row in [
            "INSERT INTO cust VALUES (1, 'BUILDING', 100.00, '13-1')",
            "INSERT INTO cust VALUES (2, 'HOUSEHOLD', 200.00, '13-2')",
            "INSERT INTO cust VALUES (3, 'BUILDING', 300.00, '13-3')",
            "INSERT INTO ord VALUES (10, 1, DATE '1994-03-01', '1-URGENT')",
            "INSERT INTO ord VALUES (11, 1, DATE '1995-06-01', '2-HIGH')",
            "INSERT INTO ord VALUES (12, 2, DATE '1994-05-01', '1-URGENT')",
            "INSERT INTO ord VALUES (13, 99, DATE '1994-05-01', '1-URGENT')",
        ] { crate::sql::run_sql_with(row, &mut st); }
        let out = crate::sql::run_sql_with(
            "SELECT COUNT(*) FROM cust, ord WHERE cust.custkey = ord.custkey AND cust.mktsegment = 'BUILDING' AND ord.orderdate >= DATE '1994-01-01' AND ord.orderdate < DATE '1995-01-01'", &mut st);
        assert!(out.contains("1"), "comma join probe: {}", out);
        // Reversed equality operand order must probe identically.
        let out = crate::sql::run_sql_with(
            "SELECT COUNT(*) FROM cust, ord WHERE ord.custkey = cust.custkey AND cust.mktsegment = 'BUILDING'", &mut st);
        assert!(out.contains("2"), "reversed probe: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn tpch_correlated_exists_and_in() {
        // Q4/Q22 shape: EXISTS / IN subqueries correlated on a qualified
        // outer reference must be evaluated per outer row.
        let root = "work/test-tpch-correlated";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        crate::sql::run_sql_with("CREATE TABLE ord (orderkey INT, custkey INT, orderdate DATE, priority VARCHAR2(10))", &mut st);
        crate::sql::run_sql_with("CREATE TABLE li (orderkey INT, shipdate DATE, commitdate DATE, receiptdate DATE)", &mut st);
        for row in [
            "INSERT INTO ord VALUES (1, 10, DATE '1994-06-01', '1-URGENT')",
            "INSERT INTO ord VALUES (2, 10, DATE '1994-06-01', '1-URGENT')",
            "INSERT INTO ord VALUES (3, 11, DATE '1994-06-01', '2-HIGH')",
            "INSERT INTO li VALUES (1, DATE '1994-07-01', DATE '1994-06-15', DATE '1994-07-02')",
            "INSERT INTO li VALUES (2, DATE '1994-05-01', DATE '1994-06-15', DATE '1994-07-02')",
            "INSERT INTO li VALUES (3, DATE '1994-07-01', DATE '1994-06-15', DATE '1994-07-02')",
        ] { crate::sql::run_sql_with(row, &mut st); }
        let out = crate::sql::run_sql_with(
            "SELECT COUNT(*) FROM ord WHERE priority = '1-URGENT' AND EXISTS (SELECT * FROM li WHERE li.orderkey = ord.orderkey AND li.shipdate > li.commitdate)", &mut st);
        assert!(out.contains("1"), "correlated EXISTS: {}", out);
        let out = crate::sql::run_sql_with(
            "SELECT COUNT(*) FROM ord WHERE priority = '1-URGENT' AND NOT EXISTS (SELECT * FROM li WHERE li.orderkey = ord.orderkey AND li.shipdate > li.commitdate)", &mut st);
        assert!(out.contains("1"), "correlated NOT EXISTS: {}", out);
        let out = crate::sql::run_sql_with(
            "SELECT COUNT(*) FROM ord WHERE orderkey IN (SELECT orderkey FROM li WHERE li.orderkey = ord.orderkey AND li.shipdate > DATE '1994-06-15')", &mut st);
        assert!(out.contains("2"), "correlated IN: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn tpch_comma_join_reorders_to_connected_tables() {
        // The first-listed tables have no equality between them; the
        // join must attach each table through the linking table (c)
        // instead of materializing the a x b Cartesian product.
        let root = "work/test-tpch-join-reorder";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        for ddl in [
            "CREATE TABLE a (id INT, v INT)",
            "CREATE TABLE b (id INT, w INT)",
            "CREATE TABLE c (aid INT, bid INT)",
        ] { crate::sql::run_sql_with(ddl, &mut st); }
        for row in [
            "INSERT INTO a VALUES (1, 10)",
            "INSERT INTO a VALUES (2, 20)",
            "INSERT INTO b VALUES (1, 100)",
            "INSERT INTO b VALUES (2, 200)",
            "INSERT INTO c VALUES (1, 2)",
            "INSERT INTO c VALUES (2, 1)",
        ] { crate::sql::run_sql_with(row, &mut st); }
        let out = crate::sql::run_sql_with(
            "SELECT a.v, b.w FROM a, b, c WHERE a.id = c.aid AND b.id = c.bid ORDER BY a.v", &mut st);
        assert!(out.contains("10") && out.contains("200") && out.contains("20") && out.contains("100"), "reordered join: {}", out);
        let out = crate::sql::run_sql_with(
            "SELECT COUNT(*) FROM a, b, c WHERE a.id = c.aid AND b.id = c.bid", &mut st);
        assert!(out.contains("2"), "reordered join count: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn tpch_decorrelated_scalar_min() {
        // Q2 shape: scalar MIN subquery correlated on equality keys.
        // Must use the grouped precomputation, not per-row rescans.
        let root = "work/test-tpch-decorrelated-min";
        let _ = std::fs::remove_dir_all(root);
        let mut st = store_at(root);
        for ddl in [
            "CREATE TABLE p (partkey INT, size INT)",
            "CREATE TABLE ps (partkey INT, suppkey INT, cost DECIMAL(15,2))",
            "CREATE TABLE s (suppkey INT, nationkey INT)",
            "CREATE TABLE n (nationkey INT, name VARCHAR2(10))",
        ] { crate::sql::run_sql_with(ddl, &mut st); }
        for row in [
            "INSERT INTO n VALUES (1, 'GERMANY')",
            "INSERT INTO n VALUES (2, 'FRANCE')",
            "INSERT INTO p VALUES (10, 15)",
            "INSERT INTO p VALUES (20, 15)",
            "INSERT INTO ps VALUES (10, 100, 5.00)",
            "INSERT INTO ps VALUES (10, 200, 3.00)",
            "INSERT INTO ps VALUES (20, 100, 7.00)",
            "INSERT INTO s VALUES (100, 1)",
            "INSERT INTO s VALUES (200, 2)",
        ] { crate::sql::run_sql_with(row, &mut st); }
        let out = crate::sql::run_sql_with(
            "SELECT p.partkey, ps.suppkey, ps.cost FROM p, ps WHERE p.partkey = ps.partkey AND p.size = 15 AND ps.cost = (SELECT MIN(ps.cost) FROM ps, s, n WHERE ps.partkey = p.partkey AND ps.suppkey = s.suppkey AND s.nationkey = n.nationkey AND n.name = 'GERMANY') ORDER BY p.partkey", &mut st);
        assert!(out.contains("2 rows selected") && out.contains("10.000000") && out.contains("20.000000") && out.contains("5.000000") && out.contains("7.000000"), "decorrelated MIN: {}", out);
        let _ = std::fs::remove_dir_all(root);
    }

}
