// ast.rs — data model shared by parser and executor.
use std::fmt;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum ColTy { Int, Float, Text, Date }

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Column {
    pub name: String,
    pub ty: ColTy,
    pub len: usize,
    pub not_null: bool,
    pub unique: bool,
    pub primary_key: bool,
    pub default: Option<Expr>,
    /// Column-level `CHECK (expr)`.
    pub check: Option<Expr>,
}

impl Default for Column {
    fn default() -> Self {
        Column { name: String::new(), ty: ColTy::Int, len: 0, not_null: false, unique: false,
                 primary_key: false, default: None, check: None }
    }
}

/// One foreign key: local columns referencing columns of another table.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default)]
pub struct ForeignKey {
    pub cols: Vec<String>,
    pub ref_table: String,
    pub ref_cols: Vec<String>,
}

/// Table-level constraints parsed from `CREATE TABLE` (kept on `Table`,
/// included in both standalone and HA snapshots).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default)]
pub struct TableConstraints {
    /// Table-level `PRIMARY KEY (cols)`.
    pub primary_key: Vec<String>,
    /// Each entry is one table-level `UNIQUE (cols)` set.
    pub unique_sets: Vec<Vec<String>>,
    /// Table-level `CHECK (expr)` expressions.
    pub checks: Vec<Expr>,
    pub foreign_keys: Vec<ForeignKey>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct Table {
    pub name: String,
    pub cols: Vec<Column>,
    pub rows: Vec<Vec<Value>>,
    pub constraints: TableConstraints,
}

impl Default for Table {
    fn default() -> Self {
        Table { name: String::new(), cols: Vec::new(), rows: Vec::new(), constraints: TableConstraints::default() }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub enum Value { Null, Int(i64), Float(f64), Text(String), Bool(bool) }

impl Value {
    // Starting at 2^53, consecutive integers can share one binary64 value.
    const INTEGER_LIMIT: u64 = 1 << f64::MANTISSA_DIGITS;

    pub(crate) fn is_wide_integer(&self) -> bool {
        matches!(self, Self::Int(n) if n.unsigned_abs() >= Self::INTEGER_LIMIT)
    }

    // Without a residual predicate even an exact floating key at 2^53
    // could match an adjacent integer in the same candidate bucket.
    pub(crate) fn narrow_key(&self) -> Option<u64> {
        let key = self.numeric_key()?;
        (f64::from_bits(key).abs() < Self::INTEGER_LIMIT as f64).then_some(key)
    }

    // Scalar operations on two i64 values fit in i128. Share SUM's
    // promotion rule only when the result cannot be stored as an i64.
    pub(crate) fn from_integer(n: i128) -> Self {
        i64::try_from(n).map(Self::Int).unwrap_or_else(|_| Self::Float(n as f64))
    }

    // Candidate keys only. Check the original predicate after probing to
    // resolve collisions between integers that round to the same float.
    pub(crate) fn numeric_key(&self) -> Option<u64> {
        match self {
            Self::Int(n) => Some((*n as f64).to_bits()),
            Self::Float(f) if f.is_finite() => Some(if *f == 0.0 { 0 } else { f.to_bits() }),
            _ => None,
        }
    }
    pub fn ty(&self) -> ColTy {
        match self { Value::Int(_) => ColTy::Int, Value::Float(_) => ColTy::Float, _ => ColTy::Text }
    }
    pub fn to_text(&self) -> String {
        match self {
            Value::Text(text) => text.clone(),
            _ => self.to_string(),
        }
    }

    pub(crate) fn write_text(&self, out: &mut impl fmt::Write) -> fmt::Result {
        match self {
            Value::Null => out.write_str("NULL"),
            Value::Int(n) => out.write_str(itoa::Buffer::new().format(*n)),
            Value::Float(n) => {
                // Direct projections promote integers to f64. Exact whole
                // values need no decimal conversion. Keep the sign of -0.
                let whole = *n as i64;
                if n.abs() < Self::INTEGER_LIMIT as f64 && (whole as f64).to_bits() == n.to_bits() {
                    out.write_str(itoa::Buffer::new().format(whole))?;
                    out.write_str(".000000000000000")
                } else {
                    write!(out, "{n:.15}")
                }
            }
            Value::Text(text) => out.write_str(text),
            Value::Bool(b) => out.write_str(if *b { "true" } else { "false" }),
        }
    }
    pub fn is_null(&self) -> bool { matches!(self, Value::Null) }
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub enum Expr {
    Lit(Value),
    Col(String),
    Bin { op: String, left: Box<Expr>, right: Box<Expr> },
    Un { op: String, inner: Box<Expr> },
    Call { name: String, args: Vec<Expr>, distinct: bool },
    /// `expr [NOT] IN (list)` — membership test (list form; subqueries are rejected).
    In { expr: Box<Expr>, list: Vec<Expr>, negated: bool },
    /// `expr [NOT] LIKE pattern [ESCAPE c]` — `%`/`_` wildcard match.
    Like { expr: Box<Expr>, pattern: Box<Expr>, escape: Option<Box<Expr>>, negated: bool },
    /// `expr [NOT] BETWEEN lo AND hi` — equivalent to `lo <= expr AND expr <= hi`.
    Between { expr: Box<Expr>, lo: Box<Expr>, hi: Box<Expr>, negated: bool },
    /// `expr IS [NOT] NULL`.
    IsNull { expr: Box<Expr>, negated: bool },
    /// `a IS [NOT] DISTINCT FROM b` — null-safe comparison.
    DistinctFrom { left: Box<Expr>, right: Box<Expr>, negated: bool },
    /// `CASE [base] WHEN v THEN r ... [ELSE r] END` (base None = searched CASE).
    Case { base: Option<Box<Expr>>, whens: Vec<(Expr, Expr)>, else_: Option<Box<Expr>> },
    /// `CAST(expr AS type)` — type is the uppercased target type name.
    Cast { expr: Box<Expr>, ty: String },
    /// Bind variable `:name` or `?` — no bindings are supplied in this clone,
    /// so it evaluates to NULL (Oracle would raise ORA-01008 at runtime).
    Bind(String),
    /// Scalar subquery `(SELECT ...)` — resolved to a literal by the executor
    /// before row evaluation (correlated subqueries are not supported).
    Subquery(Box<Statement>),
    /// `PRIOR expr` — only meaningful in a CONNECT BY condition; during
    /// hierarchical traversal it is substituted with the parent row's value.
    Prior(Box<Expr>),
    /// `expr [NOT] IN (SELECT ...)` — resolved to a list `In` by the executor.
    InSubquery { expr: Box<Expr>, subquery: Box<Statement>, negated: bool },
    /// `EXISTS (SELECT ...)` — resolved to a boolean literal by the executor.
    Exists(Box<Statement>),
    /// `left <op> ANY|ALL (SELECT ...)` — resolved to QuantifiedValues.
    Quantified { op: String, left: Box<Expr>, subquery: Box<Statement>, all: bool },
    /// Quantified comparison after the subquery has been resolved to values.
    QuantifiedValues { op: String, left: Box<Expr>, values: Vec<Value>, all: bool },
    /// `func(args) OVER (PARTITION BY ... ORDER BY ...)` — window function.
    /// Frame clauses are parsed and ignored: aggregates use the whole
    /// partition (Oracle's default for ROWS/RANGE UNBOUNDED PRECEDING rows
    /// is approximated by whole-partition for this subset).
    Window { func: String, args: Vec<Expr>, partition_by: Vec<Expr>, order_by: Vec<(Expr, bool)> },
    /// `INTERVAL '90' DAY (3)` — a date interval. Evaluates to an
    /// internal sentinel text handled by `eval_bin` when combined
    /// with a DATE value (see `interval_sentinel`).
    Interval { value: i64, unit: String },
}

/// Internal sentinel text representing an unevaluated interval, e.g.
/// `\u{1}INTERVAL:DAY:90`. Only `eval_bin` interprets it (combined with
/// a DATE text value); it never reaches result formatting.
pub fn interval_sentinel(unit: &str, value: i64) -> Value {
    Value::Text(format!("\u{1}INTERVAL:{}:{}", unit, value))
}

/// Parse an interval sentinel produced by `interval_sentinel`.
pub fn parse_interval_sentinel(text: &str) -> Option<(String, i64)> {
    let rest = text.strip_prefix("\u{1}INTERVAL:")?;
    let (unit, value) = rest.split_once(':')?;
    Some((unit.to_string(), value.parse().ok()?))
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.write_text(f)
    }
}
impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Expr::Lit(v) => write!(f, "{}", v.to_text()),
            Expr::Col(c) if c.ends_with('"') => f.write_str(c),
            Expr::Col(c) => write!(f, "\"{}\"", c),
            Expr::Prior(inner) => write!(f, "PRIOR {}", inner),
            Expr::Bin { op, left, right } => write!(f, "({} {} {})", left, op, right),
            Expr::Un { op, inner } => write!(f, "({} {})", op, inner),
            Expr::Call { name, args, distinct } => write!(f, "{}({}{})", name, if *distinct { "DISTINCT " } else { "" }, args.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", ")),
            Expr::In { expr, list, negated } => write!(f, "{}{}IN ({})", expr, if *negated { " NOT" } else { "" }, list.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", ")),
            Expr::Like { expr, pattern, negated, .. } => write!(f, "{}{}LIKE {}", expr, if *negated { " NOT" } else { "" }, pattern),
            Expr::Between { expr, lo, hi, negated } => write!(f, "{}{}BETWEEN {} AND {}", expr, if *negated { " NOT" } else { "" }, lo, hi),
            Expr::IsNull { expr, negated } => write!(f, "{} IS {}NULL", expr, if *negated { "NOT " } else { "" }),
            Expr::DistinctFrom { left, right, negated } => write!(f, "{} IS {}DISTINCT FROM {}", left, if *negated { "NOT " } else { "" }, right),
            Expr::Case { base, whens, else_ } => {
                let mut out = String::from("CASE");
                if let Some(b) = base { out.push_str(&format!(" {}", b)); }
                for (w, r) in whens { out.push_str(&format!(" WHEN {} THEN {}", w, r)); }
                if let Some(e) = else_ { out.push_str(&format!(" ELSE {}", e)); }
                out.push_str(" END");
                write!(f, "{}", out)
            }
            Expr::Cast { expr, ty } => write!(f, "CAST({} AS {})", expr, ty),
            Expr::Bind(n) => write!(f, ":{}", n),
            Expr::Subquery(_) => write!(f, "(SELECT ...)"),
            Expr::InSubquery { negated, .. } => write!(f, "{}{}IN (SELECT ...)", if *negated { "NOT " } else { "" }, ""),
            Expr::Exists(_) => write!(f, "EXISTS (SELECT ...)"),
            Expr::Quantified { op, left, all, .. } => write!(f, "{} {} {} (SELECT ...)", left, op, if *all { "ALL" } else { "ANY" }),
            Expr::QuantifiedValues { op, left, values, all } => write!(f, "{} {} {} ({})", left, op, if *all { "ALL" } else { "ANY" }, values.len()),
            Expr::Window { func, args, partition_by, order_by } => {
                let mut out = format!("{}({}) OVER (", func, args.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", "));
                if !partition_by.is_empty() { out.push_str(&format!("PARTITION BY {}", partition_by.iter().map(|e| e.to_string()).collect::<Vec<_>>().join(", "))); }
                if !order_by.is_empty() {
                    if !partition_by.is_empty() { out.push(' '); }
                    out.push_str(&format!("ORDER BY {}", order_by.iter().map(|(e, asc)| format!("{}{}", e, if *asc { "" } else { " DESC" })).collect::<Vec<_>>().join(", ")));
                }
                out.push(')');
                write!(f, "{}", out)
            }
            Expr::Interval { value, unit } => write!(f, "INTERVAL '{}' {}", value, unit),
        }
    }
}

/// `PIVOT (agg FOR col IN (v1, ...))` or
/// `UNPIVOT (value FOR name IN (c1, ...))` over the projected result.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct PivotSpec {
    pub unpivot: bool,
    /// PIVOT: aggregate function name (SUM, COUNT, ...).
    pub agg: String,
    /// PIVOT: aggregate argument expression.
    pub agg_arg: Expr,
    /// PIVOT: source column whose values become output columns.
    pub for_col: String,
    /// PIVOT: literal values; UNPIVOT: source column names.
    pub values: Vec<Value>,
    /// UNPIVOT: name of the output column holding the source column name.
    pub name_col: String,
    /// UNPIVOT: name of the output column holding the value.
    pub value_col: String,
    /// UNPIVOT: keep rows whose value is NULL.
    pub include_nulls: bool,
}

/// One `MODEL ... RULES` assignment: `measure[dim, ...] = value`.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct ModelRule {
    pub measure: String,
    pub dims: Vec<Expr>,
    pub value: Expr,
}

/// One join specification: `<lhs_table> <kind> JOIN <rhs_table> ON <lhs_col> = <rhs_col>`
/// (or `USING (col)`). `kind` is INNER | LEFT | RIGHT | FULL | CROSS. Table fields may be
/// empty when the ON side was a bare column name (resolved against combined columns).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct JoinSpec {
    pub kind: String,
    pub lhs_table: String,
    pub lhs_col: String,
    pub rhs_table: String,
    pub rhs_col: String,
    /// General `ON <condition>` expression, when present. Takes precedence
    /// over the single `lhs_col = rhs_col` equality above.
    pub on_expr: Option<Expr>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub enum Statement {
    CreateDatabase(String),
    DropDatabase(String),
    CreateTable(String, Vec<Column>, TableConstraints),
    DropTable(String, bool), // (name, if_exists)
    /// `CREATE [UNIQUE] INDEX name ON table (col [, ...])` — indexes are
    /// recorded for metadata only; the engine has no B-tree.
    CreateIndex { name: String, table: String, cols: Vec<String>, unique: bool },
    AddColumn(String, String, ColTy),
    /// `ALTER TABLE t DROP COLUMN c` / `DROP c`.
    DropColumn(String, String),
    /// `ALTER TABLE t MODIFY [ ( ] c TYPE [ ) ]` — retime the column.
    ModifyColumn(String, String, ColTy),
    Truncate(String),
    /// `CREATE VIEW name AS SELECT ...` (session-scoped definition).
    /// `CREATE VIEW name [(col, ...)] AS query` — the optional column
    /// list renames the view's columns positionally.
    CreateView(String, Vec<String>, Box<Statement>),
    DropView(String),
    Savepoint(String),
    RollbackTo(String),
    /// `CREATE TABLE name AS SELECT ...` — columns and rows from the query.
    CreateTableAs(String, Box<Statement>),
    /// `CREATE SEQUENCE name [START WITH n] [INCREMENT BY n]` — session-scoped.
    CreateSequence(String, i64, i64),
    /// `CREATE SYNONYM name FOR target`.
    CreateSynonym(String, String),
    /// `DROP SYNONYM name`.
    DropSynonym(String),
    /// `CREATE [OR REPLACE] TYPE name AS OBJECT|TABLE OF ...` (registered only).
    CreateType(String, String),
    /// `DROP TYPE name`.
    DropType(String),
    /// `ALTER TABLE old RENAME TO new`.
    RenameTable(String, String),
    /// `ALTER TABLE t RENAME [COLUMN] old TO new`.
    RenameColumn(String, String, String),
    /// Standalone `VALUES (expr, ...) [, ...]` query.
    Values(Vec<Vec<Expr>>),
    /// Privileged / session statements with no engine state: GRANT, REVOKE,
    /// COMMENT, SET TRANSACTION. Payload is the success message.
    NoOp(String),
    Insert(String, Vec<String>, Vec<Vec<Expr>>),
    /// `INSERT ... VALUES (...) RETURNING expr [, ...] INTO ...` (INTO skipped;
    /// returning values are printed after the row count).
    InsertReturning(String, Vec<String>, Vec<Vec<Expr>>, Vec<Expr>),
    /// `INSERT INTO t [(cols)] SELECT ...` — rows come from a query.
    InsertSelect(String, Vec<String>, Box<Statement>),
    /// `INSERT ALL | INSERT FIRST` — one shared SELECT feeds every
    /// `INTO table [(cols)] [WHEN cond THEN] VALUES (...)` branch.
    /// `first` selects INSERT FIRST semantics (first matching branch
    /// only); INSERT ALL applies every matching branch.
    InsertMulti { first: bool, branches: Vec<InsertMultiBranch>, query: Box<Statement> },
    /// `MERGE INTO target [alias] USING source [alias] ON cond` with optional
    /// `WHEN MATCHED THEN UPDATE SET ... [DELETE WHERE ...]` and
    /// `WHEN NOT MATCHED THEN INSERT [(cols)] VALUES (...)`.
    Merge {
        target: String,
        target_alias: Option<String>,
        source: MergeSource,
        source_alias: Option<String>,
        on: Expr,
        matched: Option<Vec<(String, Expr)>>,
        matched_delete: Option<Expr>,
        not_matched: Option<(Vec<String>, Vec<Expr>)>,
    },
    Select {
        tables: Vec<String>,
        joins: Vec<JoinSpec>,
        cols: Vec<String>,
        select_exprs: Vec<Expr>,
        where_expr: Option<Expr>,
        group_by: Vec<Expr>,
        having: Option<Expr>,
        /// (key, ascending, nulls_first)
        order: Vec<(String, bool, bool)>,
        limit: Option<i64>,
        distinct: bool,
        for_update: bool,
        /// `OFFSET n ROWS` (applied before FETCH/LIMIT).
        offset: Option<i64>,
        /// `FETCH FIRST n ROWS WITH TIES` (extend past the limit while the
        /// ORDER BY keys tie with the last kept row).
        fetch_with_ties: bool,
        /// Expanded GROUPING SETS / ROLLUP / CUBE: one key list per grouping
        /// set. Empty means a single implicit set equal to `group_by`.
        grouping_sets: Vec<Vec<Expr>>,
        /// `FETCH FIRST n PERCENT` (limit is a percentage of the row count).
        fetch_percent: bool,
        /// `SAMPLE n [SEED (k)]`: deterministic seeded row sampling, percent.
        sample: Option<(i64, Option<i64>)>,
        /// `CONNECT BY [NOCYCLE] cond` condition (PRIOR-marked).
        connect_by: Option<Expr>,
        /// `START WITH cond` for hierarchical queries.
        connect_start: Option<Expr>,
        /// `CONNECT BY NOCYCLE`: skip children already on the current path.
        connect_nocycle: bool,
        /// `PIVOT` / `UNPIVOT` applied to the projected result.
        pivot: Option<PivotSpec>,
        /// `MODEL ... RULES` assignments applied row-wise to the result.
        model_rules: Vec<ModelRule>,
        /// Derived tables / CTEs materialized before this query runs:
        /// (name, defining query). Includes FROM `(SELECT ...) alias` and
        /// `WITH name AS (...)`.
        /// Derived relations: (alias, query, positional column renames).
        derived: Vec<(String, Box<Statement>, Vec<String>)>,
    },
    /// Compound query: `left <op> [ALL] right` (UNION / INTERSECT / MINUS / EXCEPT).
    Compound { op: String, all: bool, left: Box<Statement>, right: Box<Statement>,
               /// Compound-level ORDER BY / LIMIT (after all set operations).
               order: Vec<(String, bool, bool)>, limit: Option<i64> },
    /// Syntax recognized but not executable in this clone; carries the user-facing message.
    Error(String),
    Update(String, Vec<(String, Expr)>, Option<Expr>),
    Delete(String, Option<Expr>),
    /// `UPDATE target SET ... FROM from_tables [joins] WHERE cond` —
    /// assignments and the condition see the combined target+FROM row.
    UpdateFrom { table: String, assigns: Vec<(String, Expr)>, from_tables: Vec<String>, joins: Vec<JoinSpec>, cond: Option<Expr> },
    /// `DELETE FROM target USING from_tables [joins] WHERE cond` — a target
    /// row is deleted when some FROM combination satisfies the condition.
    DeleteUsing { table: String, from_tables: Vec<String>, joins: Vec<JoinSpec>, cond: Option<Expr> },
    Commit,
    Rollback,
    Describe(String),
    Show(Option<String>, Option<String>),
    Empty,
    /// Anonymous PL/SQL block: `DECLARE ... BEGIN ... [EXCEPTION ...] END`.
    PlBlock(Box<crate::sql::plsql::PlBlock>),
    /// `CREATE [OR REPLACE] PROCEDURE|FUNCTION ...` — stored session-scoped.
    CreateRoutine(Box<crate::sql::plsql::PlRoutine>),
    /// Top-level `CALL name(args);`.
    CallRoutine { name: String, args: Vec<Expr> },
    /// `DROP PROCEDURE|FUNCTION name`.
    DropRoutine(String),
    // Stored catalogs encode enum tags and fields by position. Preserve
    // Compound's original layout, and append new query stages at the end.
    QueryTail {
        query: Box<Statement>,
        order: Vec<(String, bool, bool)>,
        limit: Option<i64>,
        offset: Option<i64>,
        fetch_with_ties: bool,
        fetch_percent: bool,
    },
}
/// Source of a MERGE: a plain table or a subquery.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub enum MergeSource {
    Table(String),
    Query(Box<Statement>),
}

/// One `INTO ... [WHEN cond THEN] VALUES (...)` branch of INSERT ALL/FIRST.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct InsertMultiBranch {
    pub table: String,
    pub cols: Vec<String>,
    pub when: Option<Expr>,
    pub values: Vec<Vec<Expr>>,
}
