// parser.rs — recursive-descent SQL parser for the supported surface.
//
// Surface (Oracle 23ai SQLRF subset): SELECT [DISTINCT|ALL] with *, table.*,
// expressions, aliases; FROM with table refs, aliases, comma joins and
// INNER/LEFT/RIGHT/FULL/CROSS [OUTER] JOIN ... ON/USING; WHERE with
// comparison / AND / OR / NOT / IN / LIKE [ESCAPE] / BETWEEN / IS [NOT] NULL;
// GROUP BY / HAVING; ORDER BY (col | position, ASC/DESC, multi); LIMIT and
// FETCH FIRST/NEXT n ROWS [ONLY]; FOR UPDATE (parsed, not enforced); set
// operators UNION [ALL] / INTERSECT [ALL] / MINUS [ALL] / EXCEPT [ALL].
// DDL: CREATE/DROP DATABASE|TABLE|INDEX, ALTER TABLE ADD [COLUMN].
// DML: INSERT [cols] VALUES, UPDATE SET, DELETE. TCL: COMMIT/ROLLBACK.
// Misc: DESCRIBE/DESC/EXPLAIN, SHOW TABLES|DATABASES.
//
// Unsupported constructs yield Statement::Error with an Oracle-style message
// (subqueries, WITH factoring, hierarchical queries, PL/SQL, RMAN).
//
// Lexing notes: the lexer uppercases unquoted identifiers (Oracle normalizes
// them), emits comparison/arithmetic operators as Tok::Op and keeps structural
// punctuation ( ) , . as Tok::Punct. This parser consumes both kinds.
use super::lexer::Tok;
use super::ast::{Statement, Expr, Value, Column, ColTy, JoinSpec};

/// Function names the executor knows (scalar + aggregate). Anything else is
/// rejected at parse time with ORA-00904 instead of silently yielding NULL.
const KNOWN_FUNCTIONS: &[&str] = &[
    "ABS", "ASCII", "AVG", "CEIL", "CHR", "COALESCE", "COUNT", "CURRENT_DATE",
    "CURRENT_TIMESTAMP", "DECODE", "FLOOR", "GREATEST", "INITCAP", "INSTR",
    "LEAST", "LENGTH", "LOWER", "LPAD", "MAX", "MIN", "MOD", "NULLIF", "NVL",
    "NVL2", "POWER", "RANK", "REPLACE", "ROUND", "ROW_NUMBER", "RPAD", "SQRT", "STDDEV", "SUBSTR", "SUM", "VARIANCE",
    "ADD_MONTHS", "CONNECT_BY_ROOT", "CONVERT", "CORR", "CURRVAL", "GROUPING", "EXTRACT", "LISTAGG", "MEDIAN", "MONTHS_BETWEEN", "LAST_DAY", "NEXT_DAY", "NEXTVAL", "REGEXP_COUNT", "REGEXP_LIKE", "REGEXP_REPLACE", "REGR_AVGX", "REGR_AVGY", "REGR_COUNT", "REGR_INTERCEPT", "REGR_R2", "REGR_SLOPE", "REGR_SXX", "REGR_SXY", "REGR_SYY", "REGEXP_SUBSTR", "TRANSLATE", "UID", "USER", "XMLAGG",
    "SYSDATE", "SYSTIMESTAMP", "TO_CHAR", "TO_DATE", "TO_NUMBER", "TRIM",
    "TRUNC", "UPPER",
];

/// Keywords that can never be a bare column/table alias.
const STOP_KWS: &[&str] = &[
    "FROM","WHERE","GROUP","HAVING","ORDER","LIMIT","FETCH","FOR","UNION","INTERSECT",
    "MINUS","EXCEPT","JOIN","INNER","LEFT","RIGHT","FULL","CROSS","NATURAL","ON","USING","ASC","DESC",
    "AND","OR","NOT","IN","LIKE","BETWEEN","IS","NULL","ESCAPE","START","WITH","CONNECT",
    "SET","VALUES","INTO","AS","SELECT","INSERT","UPDATE","DELETE","CREATE","DROP","ALTER",
    "COMMIT","ROLLBACK","DESCRIBE","DESC","SHOW","TABLE","INDEX","DATABASE","ADD","COLUMN",
    "PRIMARY","UNIQUE","REFERENCES","CHECK","DEFAULT","CONSTRAINT","OUTER","NEXT","ROW","ROWS",
    "ONLY","BY","ALL","DISTINCT","OFFSET","SAMPLE","TABLESAMPLE","SEED","BLOCK","PIVOT","UNPIVOT","INCLUDE","EXCLUDE","MODEL","RULES","LATERAL","TABLE",
];

pub struct Parser {
    toks: Vec<Tok>,
    i: usize,
    /// alias -> real table name (uppercased), populated by FROM/JOIN clauses.
    aliases: Vec<(String, String)>,
    /// first unrecoverable construct, surfaced as Statement::Error.
    err: Option<String>,
    /// True while parsing a PL/SQL body: unknown function names are kept
    /// (they may be user-defined routines) instead of raising ORA-00904.
    in_plsql: bool,
}

impl Parser {
    pub fn new(toks: Vec<Tok>) -> Self { Parser { toks, i: 0, aliases: Vec::new(), err: None, in_plsql: false } }

    pub(crate) fn set_plsql_context(&mut self, enabled: bool) { self.in_plsql = enabled; }
    pub(crate) fn in_plsql_context(&self) -> bool { self.in_plsql }

    pub(crate) fn peek(&self) -> &Tok { self.toks.get(self.i).unwrap_or(&Tok::Eof) }
    pub(crate) fn peek_at(&self, k: usize) -> &Tok { self.toks.get(self.i + k).unwrap_or(&Tok::Eof) }
    pub(crate) fn next(&mut self) -> Tok { let t = self.peek().clone(); if self.i < self.toks.len() { self.i += 1; } t }
    pub(crate) fn at_op(&self, op: &str) -> bool { matches!(self.peek(), Tok::Op(o) if o == op) }
    pub(crate) fn eat_op(&mut self, op: &str) -> bool { if self.at_op(op) { self.next(); true } else { false } }
    pub(crate) fn at_punct(&self, c: char) -> bool { matches!(self.peek(), Tok::Punct(x) if *x == c) }
    pub(crate) fn eat_punct(&mut self, c: char) -> bool { if self.at_punct(c) { self.next(); true } else { false } }
    pub(crate) fn is_kw(&self, k: &str) -> bool { matches!(self.peek(), Tok::Ident(s) if s == k) }
    pub(crate) fn eat_kw(&mut self, k: &str) -> bool { if self.is_kw(k) { self.next(); true } else { false } }
    /// Consume tokens to end of statement (for statements whose body has
    /// no engine effect, e.g. GRANT ... ON ... TO ...).
    fn consume_rest(&mut self) { while !matches!(self.peek(), Tok::Eof) { self.next(); } }

    pub(crate) fn ident(&mut self) -> String { match self.next() { Tok::Ident(s) | Tok::QuotedIdent(s) => s, _ => String::new() } }
    pub(crate) fn number(&mut self) -> i64 { match self.next() { Tok::Number(v) => v, _ => 0 } }

    fn resolve_alias(&self, t: &str) -> String {
        self.aliases.iter().find(|(a, _)| a == t).map(|(_, r)| r.clone()).unwrap_or_else(|| t.to_string())
    }

    // A write target cannot fall back to an unqualified source column.
    // Read each identifier separately so quoted dots stay in the name.
    fn merge_column(&mut self, owner: &str) -> String {
        let first = self.ident();
        if !self.eat_punct('.') {
            return first;
        }
        let column = self.ident();
        if !first.eq_ignore_ascii_case(owner) || column.is_empty() {
            self.err.get_or_insert_with(|| {
                format!("ORA-00904: invalid identifier: {first}.{column}")
            });
        }
        column
    }

    pub fn parse(mut self) -> Statement {
        if let Tok::Error(message) = self.peek() {
            return Statement::Error((*message).into());
        }
        let stmt = self.parse_stmt();
        if matches!(stmt, Statement::Error(_)) { return stmt; }
        if let Some(e) = self.err.take() { return Statement::Error(e); }
        self.eat_punct(';');
        if !matches!(self.peek(), Tok::Eof) {
            return Statement::Error("ORA-00911: invalid character".to_string());
        }
        stmt
    }

    pub(crate) fn parse_stmt(&mut self) -> Statement {
        // Parenthesized query: (SELECT ...) [UNION ...]
        if self.at_punct('(') && matches!(self.peek_at(1), Tok::Ident(s) if s == "SELECT" || s == "WITH") {
            return self.parse_select_query();
        }
        let kw = match self.peek() { Tok::Ident(s) => s.clone(), _ => return Statement::Empty };
        match kw.as_str() {
            "DECLARE" | "BEGIN" => crate::sql::plsql::parse_pl_block_statement(self),
            "CALL" => {
                self.next();
                let name = self.ident();
                let mut args = Vec::new();
                if self.eat_punct('(') {
                    if !self.at_punct(')') {
                        loop { args.push(self.condition()); if !self.eat_punct(',') { break; } }
                    }
                    self.eat_punct(')');
                }
                Statement::CallRoutine { name, args }
            }
            "SELECT" => self.parse_select_query(),
            "WITH" => self.parse_with(),
            "VALUES" => { self.next(); Statement::Values(self.values_list()) }
            "GRANT" => { self.consume_rest(); Statement::NoOp("Grant succeeded".to_string()) }
            "REVOKE" => { self.consume_rest(); Statement::NoOp("Revoke succeeded".to_string()) }
            "COMMENT" => { self.consume_rest(); Statement::NoOp("Comment stored".to_string()) }
            "SET" => { self.next();
                if self.eat_kw("TRANSACTION") { self.consume_rest(); Statement::NoOp("SET TRANSACTION succeeded".to_string()) }
                else { Statement::Error("ORA-00900: unsupported SET statement".into()) } }
            "CREATE" => { self.next();
                if self.eat_kw("DATABASE") { let name = self.ident(); Statement::CreateDatabase(name) }
                else if self.eat_kw("VIEW") {
                    let name = self.ident();
                    let columns = self.parse_optional_column_list();
                    self.eat_kw("AS");
                    let query = if self.eat_kw("WITH") { self.parse_with() } else { self.parse_select_query() };
                    Statement::CreateView(name, columns, Box::new(query))
                }
                else if self.eat_kw("TABLE") {
                    let name = self.ident();
                    if self.eat_kw("AS") {
                        let query = if self.eat_kw("WITH") { self.parse_with() } else { self.parse_select_query() };
                        Statement::CreateTableAs(name, Box::new(query))
                    } else { self.parse_create_table_rest(name) }
                }
                else if self.eat_kw("UNIQUE") { self.eat_kw("INDEX"); self.parse_create_index(true) }
                else if self.eat_kw("INDEX") { self.parse_create_index(false) }
                else if self.eat_kw("SEQUENCE") {
                    let name = self.ident();
                    let (mut start, mut increment) = (1i64, 1i64);
                    // Optional clauses: START WITH n, INCREMENT BY n; other
                    // options (MINVALUE/MAXVALUE/CACHE/CYCLE/...) are
                    // consumed and ignored — they do not affect values here.
                    while let Tok::Ident(kw) = self.peek() {
                        match kw.as_str() {
                            "START" => { self.next(); self.eat_kw("WITH"); if let Tok::Number(n) = self.next() { start = n; } }
                            "INCREMENT" => { self.next(); self.eat_kw("BY"); if let Tok::Number(n) = self.next() { increment = n; } }
                            "MINVALUE" | "MAXVALUE" | "CACHE" | "NOCACHE" | "CYCLE" | "NOCYCLE" | "ORDER" | "NOORDER" | "NOMAXVALUE" | "NOMINVALUE" => {
                                self.next(); self.eat_kw("BY"); if matches!(self.peek(), Tok::Number(_)) { self.next(); }
                            }
                            _ => break,
                        }
                    }
                    Statement::CreateSequence(name, start, increment)
                }
                else if self.eat_kw("SYNONYM") {
                    let name = self.ident();
                    self.eat_kw("FOR");
                    Statement::CreateSynonym(name, self.ident())
                }
                else if self.eat_kw("TYPE") { self.parse_create_type() }
                else if self.eat_kw("OR") {
                    self.eat_kw("REPLACE");
                    if self.is_kw("TYPE") { self.next(); self.parse_create_type() }
                    else if self.is_kw("PROCEDURE") || self.is_kw("FUNCTION") {
                        crate::sql::plsql::parse_create_routine(self)
                    } else { Statement::Error("ORA-00900: invalid CREATE OR REPLACE statement".into()) }
                }
                else if self.is_kw("PROCEDURE") || self.is_kw("FUNCTION") {
                    crate::sql::plsql::parse_create_routine(self)
                }
                else { Statement::Error("ORA-00900: invalid CREATE statement".into()) } }
            "DROP" => { self.next();
                if self.eat_kw("DATABASE") { let name = self.ident(); Statement::DropDatabase(name) }
                else if self.eat_kw("SYNONYM") { Statement::DropSynonym(self.ident()) }
                else if self.eat_kw("TYPE") { Statement::DropType(self.ident()) }
                else if self.eat_kw("VIEW") { Statement::DropView(self.ident()) }
                else if self.eat_kw("PROCEDURE") || self.eat_kw("FUNCTION") { Statement::DropRoutine(self.ident()) }
                else if self.eat_kw("TABLE") {
                    let if_exists = self.eat_kw("IF") && self.eat_kw("EXISTS");
                    let name = self.ident();
                    if self.eat_kw("CASCADE") { self.eat_kw("CONSTRAINTS"); }
                    Statement::DropTable(name, if_exists)
                }
                else { Statement::Error("ORA-00900: invalid DROP statement".into()) } }
            "TRUNCATE" => { self.next(); self.eat_kw("TABLE"); Statement::Truncate(self.ident()) }
            "ALTER" => { self.next();
                if self.eat_kw("TABLE") {
                    let t = self.ident();
                    if self.eat_kw("ADD") {
                        self.eat_kw("COLUMN");
                        self.eat_punct('(');
                        let c = self.ident(); let ty = self.column_type();
                        self.skip_parens();
                        return Statement::AddColumn(t, c, ty);
                    }
                    if self.eat_kw("DROP") {
                        self.eat_kw("COLUMN");
                        return Statement::DropColumn(t, self.ident());
                    }
                    if self.eat_kw("MODIFY") {
                        self.eat_punct('(');
                        let c = self.ident(); let ty = self.column_type();
                        self.skip_parens();
                        return Statement::ModifyColumn(t, c, ty);
                    }
                    if self.eat_kw("RENAME") {
                        if self.is_kw("TO") {
                            self.next();
                            return Statement::RenameTable(t, self.ident());
                        }
                        self.eat_kw("COLUMN");
                        let old_name = self.ident();
                        self.eat_kw("TO");
                        return Statement::RenameColumn(t, old_name, self.ident());
                    }
                }
                Statement::Error("ORA-00900: invalid ALTER TABLE statement".into()) }
            "INSERT" => { self.next();
                if self.is_kw("ALL") || self.is_kw("FIRST") {
                    return self.parse_insert_multi();
                }
                self.eat_kw("INTO"); let table = self.ident();
                let mut cols = Vec::new();
                if self.eat_punct('(') {
                    if !self.at_punct(')') { loop { cols.push(self.ident()); if !self.eat_punct(',') { break; } } }
                    self.eat_punct(')');
                }
                if self.eat_kw("VALUES") {
                    let vals = self.values_list();
                    if self.eat_kw("RETURNING") {
                        let mut returning = Vec::new();
                        loop { returning.push(self.condition()); if !self.eat_punct(',') { break; } }
                        if self.eat_kw("INTO") { self.skip_until_comma_or_paren(); } // INTO targets not supported
                        Statement::InsertReturning(table, cols, vals, returning)
                    } else {
                        Statement::Insert(table, cols, vals)
                    }
                } else if matches!(self.peek(), Tok::Ident(s) if s == "SELECT" || s == "WITH") {
                    let query = if self.eat_kw("WITH") { self.parse_with() } else { self.parse_select_query() };
                    Statement::InsertSelect(table, cols, Box::new(query))
                } else {
                    self.err.get_or_insert_with(|| "ORA-00936: missing expression (expected VALUES or SELECT)".to_string());
                    Statement::Insert(table, cols, Vec::new()) } }
            "MERGE" => self.parse_merge(),
            "UPDATE" => { self.next(); let table = self.ident(); self.eat_kw("SET");
                let mut assigns = Vec::new();
                loop { let c = self.ident(); self.eat_op("="); let e = self.condition(); assigns.push((c, e)); if !self.eat_punct(',') { break; } }
                if self.eat_kw("FROM") {
                    let (from_tables, joins) = self.parse_from_sources();
                    let cond = self.opt_where();
                    Statement::UpdateFrom { table, assigns, from_tables, joins, cond }
                } else {
                    let cond = self.opt_where();
                    Statement::Update(table, assigns, cond)
                } }
            "DELETE" => { self.next(); self.eat_kw("FROM"); let table = self.ident();
                if self.eat_kw("USING") {
                    let (from_tables, joins) = self.parse_from_sources();
                    let cond = self.opt_where();
                    Statement::DeleteUsing { table, from_tables, joins, cond }
                } else {
                    let cond = self.opt_where();
                    Statement::Delete(table, cond)
                } }
            "COMMIT" => { self.next(); Statement::Commit }
            "SAVEPOINT" => { self.next(); Statement::Savepoint(self.ident()) }
            "ROLLBACK" => { self.next();
                if self.eat_kw("TO") { self.eat_kw("SAVEPOINT"); Statement::RollbackTo(self.ident()) }
                else { Statement::Rollback } }
            "DESCRIBE" | "DESC" | "EXPLAIN" => { self.next(); let name = self.ident(); Statement::Describe(name) }
            "SHOW" => { self.next(); let kind = self.opt_kind(); let name = self.opt_name(); Statement::Show(kind, name) }
            "WITH" => { self.next(); Statement::Error("ORA-00928: missing SELECT (WITH factoring is not supported in this clone)".into()) }
            _ => Statement::Error(format!("ORA-00900: invalid SQL statement ({})", kw)),
        }
    }

    /// `MERGE INTO target [alias] USING source [alias] ON (cond)`
    /// `[WHEN MATCHED THEN UPDATE SET ... [DELETE WHERE cond]]`
    /// `[WHEN NOT MATCHED THEN INSERT [(cols)] VALUES (...)]`.
    fn parse_merge(&mut self) -> Statement {
        self.next(); // MERGE
        self.eat_kw("INTO");
        let (target, target_alias) = self.table_ref();
        let owner = target_alias.as_deref().unwrap_or(&target);
        self.eat_kw("USING");
        let (source, source_alias) = if self.at_punct('(') && matches!(self.peek_at(1), Tok::Ident(s) if s == "SELECT") {
            self.next(); // (
            let query = self.parse_select_query();
            self.eat_punct(')');
            let alias = if self.eat_kw("AS") { Some(self.ident()) } else {
                let a = self.ident(); if a.is_empty() { None } else { Some(a) }
            };
            (crate::sql::ast::MergeSource::Query(Box::new(query)), alias)
        } else {
            let (name, alias) = self.table_ref();
            (crate::sql::ast::MergeSource::Table(name), alias)
        };
        self.eat_kw("ON");
        let on = if self.eat_punct('(') { let e = self.condition(); self.eat_punct(')'); e } else { self.condition() };
        let mut matched = None;
        let mut matched_delete = None;
        let mut not_matched = None;
        while self.eat_kw("WHEN") {
            if self.eat_kw("MATCHED") {
                self.eat_kw("THEN"); self.eat_kw("UPDATE"); self.eat_kw("SET");
                let mut assigns = Vec::new();
                loop {
                    let column = self.merge_column(owner);
                    if !self.eat_op("=") {
                        return Statement::Error("ORA-00927: missing equal sign".into());
                    }
                    assigns.push((column, self.condition()));
                    if !self.eat_punct(',') { break; }
                }
                matched = Some(assigns);
                if self.eat_kw("DELETE") { self.eat_kw("WHERE"); matched_delete = Some(self.condition()); }
            } else if self.eat_kw("NOT") {
                self.eat_kw("MATCHED"); self.eat_kw("THEN"); self.eat_kw("INSERT");
                let mut cols = Vec::new();
                if self.eat_punct('(') {
                    if !self.at_punct(')') {
                        loop {
                            cols.push(self.merge_column(owner));
                            if !self.eat_punct(',') { break; }
                        }
                    }
                    self.eat_punct(')');
                }
                self.eat_kw("VALUES");
                self.eat_punct('(');
                let mut exprs = Vec::new();
                if !self.at_punct(')') {
                    loop { exprs.push(self.condition()); if !self.eat_punct(',') { break; } }
                }
                self.eat_punct(')');
                not_matched = Some((cols, exprs));
            } else { break; }
        }
        // Embedded PL/SQL calls parse_stmt directly, bypassing parse().
        if let Some(error) = self.err.take() {
            return Statement::Error(error);
        }
        Statement::Merge { target, target_alias, source, source_alias, on, matched, matched_delete, not_matched }
    }

    fn opt_kind(&mut self) -> Option<String> {
        if self.is_kw("TABLES") || self.is_kw("DATABASES") { match self.next() { Tok::Ident(k) => Some(k.to_uppercase()), _ => None } } else { None }
    }
    fn opt_name(&mut self) -> Option<String> {
        if matches!(self.peek(), Tok::Ident(_)) { Some(self.ident()) } else { None }
    }
    fn opt_where(&mut self) -> Option<Expr> {
        if self.eat_kw("WHERE") { Some(self.condition()) } else { None }
    }

    pub(crate) fn column_type(&mut self) -> ColTy {
        if self.eat_kw("NUMBER") || self.eat_kw("INT") || self.eat_kw("INTEGER") || self.eat_kw("SMALLINT") || self.eat_kw("BIGINT") { ColTy::Int }
        else if self.eat_kw("FLOAT") || self.eat_kw("REAL") || self.eat_kw("BINARY_FLOAT") || self.eat_kw("BINARY_DOUBLE") || self.eat_kw("DECIMAL") || self.eat_kw("NUMERIC") || self.eat_kw("DOUBLE") { ColTy::Float }
        else if self.eat_kw("DATE") || self.eat_kw("TIMESTAMP") { ColTy::Date }
        else { ColTy::Text } // VARCHAR/VARCHAR2/CHAR/NCHAR/CLOB/TEXT/STRING/default
    }

    /// Skip a balanced (...) group, including the opening punct if present.
    pub(crate) fn skip_parens(&mut self) {
        if self.eat_punct('(') {
            let mut depth = 1;
            while depth > 0 {
                match self.next() {
                    Tok::Punct('(') => depth += 1,
                    Tok::Punct(')') => depth -= 1,
                    Tok::Eof => break,
                    _ => {}
                }
            }
        }
    }

    /// Skip tokens until a top-level ',' or ')' (column/constraint trailers).
    fn skip_until_comma_or_paren(&mut self) {
        let mut depth = 0;
        loop {
            match self.peek() {
                Tok::Eof => break,
                Tok::Punct(',') if depth == 0 => break,
                Tok::Punct(')') if depth == 0 => break,
                Tok::Punct('(') => { depth += 1; self.next(); }
                Tok::Punct(')') => { depth -= 1; self.next(); }
                _ => { self.next(); }
            }
        }
    }

    fn parse_create_table(&mut self) -> Statement {
        let name = self.ident();
        self.parse_create_table_rest(name)
    }

    fn parse_create_table_rest(&mut self, name: String) -> Statement {
        let mut cols: Vec<Column> = Vec::new();
        let mut constraints = crate::sql::ast::TableConstraints::default();
        if self.eat_punct('(') {
            loop {
                if self.eat_kw("CONSTRAINT") { self.ident(); } // optional constraint name
                if matches!(self.peek(), Tok::Ident(s) if matches!(s.as_str(), "PRIMARY"|"UNIQUE"|"FOREIGN"|"CHECK")) {
                    self.parse_table_constraint(&mut constraints);
                } else {
                    let cname = self.ident();
                    if cname.is_empty() { break; }
                    let ty = self.column_type();
                    // column_type does not consume textual type names
                    // (VARCHAR2, CHAR, CLOB, ...); swallow one here so the
                    // (length) parse and constraint trailers see the right token.
                    if matches!(self.peek(), Tok::Ident(s) if matches!(s.as_str(), "VARCHAR"|"VARCHAR2"|"CHAR"|"NCHAR"|"CLOB"|"NCLOB"|"BLOB"|"RAW"|"LONG")) {
                        self.next();
                    }
                    // optional (precision[,scale]) / (length)
                    let len = if self.at_punct('(') {
                        self.next();
                        let l = match self.peek() { Tok::Number(n) => *n, _ => 0 };
                        let mut depth = 1;
                        while depth > 0 { match self.next() { Tok::Punct('(') => depth += 1, Tok::Punct(')') => depth -= 1, Tok::Eof => break, _ => {} } }
                        l as usize
                    } else { 0 };
                    let mut col = Column { name: cname, ty, len, ..Default::default() };
                    self.parse_column_constraints(&mut col, &mut constraints);
                    cols.push(col);
                }
                if !self.eat_punct(',') { break; }
                if self.at_punct(')') { break; }
            }
            self.eat_punct(')');
        }
        Statement::CreateTable(name, cols, constraints)
    }

    /// Column trailers after the type: PRIMARY KEY / NOT NULL / NULL /
    /// UNIQUE / DEFAULT expr / CHECK (expr) / REFERENCES t [(col)].
    fn parse_column_constraints(&mut self, col: &mut Column, constraints: &mut crate::sql::ast::TableConstraints) {
        loop {
            if self.eat_kw("PRIMARY") {
                self.eat_kw("KEY");
                col.primary_key = true; col.not_null = true; col.unique = true;
            } else if self.eat_kw("NOT") {
                self.eat_kw("NULL"); col.not_null = true;
            } else if self.eat_kw("NULL") {
                col.not_null = false;
            } else if self.eat_kw("UNIQUE") {
                col.unique = true;
            } else if self.eat_kw("DEFAULT") {
                col.default = Some(self.condition());
            } else if self.eat_kw("CHECK") {
                self.eat_punct('(');
                col.check = Some(self.condition());
                self.eat_punct(')');
            } else if self.eat_kw("REFERENCES") {
                let ref_table = self.ident();
                let mut ref_cols = Vec::new();
                if self.eat_punct('(') {
                    loop { ref_cols.push(self.ident()); if !self.eat_punct(',') { break; } }
                    self.eat_punct(')');
                }
                constraints.foreign_keys.push(crate::sql::ast::ForeignKey {
                    cols: vec![col.name.clone()], ref_table, ref_cols });
                // Optional ON DELETE / ON UPDATE actions: not enforced.
                while self.eat_kw("ON") { let _ = self.ident(); let _ = self.ident(); }
            } else { break; }
        }
    }

    /// Table-level: PRIMARY KEY (cols) / UNIQUE (cols) / CHECK (expr) /
    /// FOREIGN KEY (cols) REFERENCES t [(cols)].
    fn parse_table_constraint(&mut self, constraints: &mut crate::sql::ast::TableConstraints) {
        if self.eat_kw("PRIMARY") {
            self.eat_kw("KEY");
            constraints.primary_key = self.paren_ident_list();
        } else if self.eat_kw("UNIQUE") {
            constraints.unique_sets.push(self.paren_ident_list());
        } else if self.eat_kw("CHECK") {
            self.eat_punct('(');
            constraints.checks.push(self.condition());
            self.eat_punct(')');
        } else if self.eat_kw("FOREIGN") {
            self.eat_kw("KEY");
            let cols = self.paren_ident_list();
            self.eat_kw("REFERENCES");
            let ref_table = self.ident();
            let ref_cols = if self.at_punct('(') { self.paren_ident_list() } else { Vec::new() };
            constraints.foreign_keys.push(crate::sql::ast::ForeignKey { cols, ref_table, ref_cols });
            while self.eat_kw("ON") { let _ = self.ident(); let _ = self.ident(); }
        }
    }

    /// `(name, name, ...)` identifier list.
    fn paren_ident_list(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        if self.eat_punct('(') {
            if !self.at_punct(')') {
                loop { out.push(self.ident()); if !self.eat_punct(',') { break; } }
            }
            self.eat_punct(')');
        }
        out
    }

    fn parse_create_index(&mut self, unique: bool) -> Statement {
        let name = self.ident();
        self.eat_kw("ON");
        let table = self.ident();
        let mut cols = Vec::new();
        if self.eat_punct('(') {
            if !self.at_punct(')') {
                loop {
                    let c = self.ident();
                    self.eat_kw("ASC"); self.eat_kw("DESC"); // ordering accepted, not stored
                    cols.push(c);
                    if !self.eat_punct(',') { break; }
                }
            }
            self.eat_punct(')');
        }
        // Optional `USING BTREE` / `USING HASH` trailer.
        if self.eat_kw("USING") { self.ident(); }
        Statement::CreateIndex { name, table, cols, unique }
    }

    /// `TYPE name AS OBJECT (...)` / `TYPE name AS TABLE OF type (...)` —
    /// the attribute list is skipped; the type is registered by name/kind.
    fn parse_create_type(&mut self) -> Statement {
        let name = self.ident();
        self.eat_kw("AS");
        let kind = if self.eat_kw("OBJECT") {
            self.skip_parens();
            "OBJECT"
        } else if self.eat_kw("TABLE") {
            self.eat_kw("OF");
            self.ident(); // element type name
            if self.at_punct('(') { self.skip_parens(); }
            "TABLE OF"
        } else { "OBJECT" };
        Statement::CreateType(name, kind.to_string())
    }

    /// Keep a sign with its numeric literal so INSERT can bind the row
    /// before execution. Parse the entire item first to preserve precedence.
    fn values_item(&mut self) -> Expr {
        let expression = self.condition();
        let Expr::Un { op, inner } = &expression else {
            return expression;
        };
        let number = match (op.as_str(), inner.as_ref()) {
            ("+", Expr::Lit(value @ (Value::Int(_) | Value::Float(_)))) => Some(value.clone()),
            ("-", Expr::Lit(Value::Int(n))) => n.checked_neg().map(Value::Int),
            ("-", Expr::Lit(Value::Float(n))) => Some(Value::Float(-n)),
            _ => None,
        };
        number.map(Expr::Lit).unwrap_or(expression)
    }

    fn values_list(&mut self) -> Vec<Vec<Expr>> {
        let mut rows = Vec::new();
        loop {
            self.eat_punct('(');
            let mut row = Vec::new();
            if !self.at_punct(')') {
                loop { row.push(self.values_item()); if !self.eat_punct(',') { break; } }
            }
            self.eat_punct(')');
            rows.push(row);
            if !self.eat_punct(',') { break; }
        }
        rows
    }

    /// `INSERT ALL|FIRST INTO ... [WHEN cond THEN] VALUES (...) [INTO ...]* SELECT ...`
    /// Each branch is evaluated against every row of the shared query; FIRST
    /// stops at the first matching branch for a given query row.
    fn parse_insert_multi(&mut self) -> Statement {
        let first = if self.eat_kw("FIRST") { true } else { self.eat_kw("ALL"); false };
        let mut branches = Vec::new();
        loop {
            let when = if self.eat_kw("WHEN") {
                let cond = self.condition();
                self.eat_kw("THEN");
                Some(cond)
            } else { None };
            self.eat_kw("INTO");
            let table = self.ident();
            let mut cols = Vec::new();
            if self.eat_punct('(') {
                if !self.at_punct(')') { loop { cols.push(self.ident()); if !self.eat_punct(',') { break; } } }
                self.eat_punct(')');
            }
            self.eat_kw("VALUES");
            let values = self.values_list();
            branches.push(crate::sql::ast::InsertMultiBranch { table, cols, when, values });
            if !self.is_kw("INTO") && !self.is_kw("WHEN") { break; }
        }
        let query = if self.eat_kw("WITH") { self.parse_with() } else { self.parse_select_query() };
        Statement::InsertMulti { first, branches, query: Box::new(query) }
    }

    /// FROM-clause sources for UPDATE ... FROM / DELETE ... USING:
    /// a table plus comma / JOIN sources (plain tables only; derived tables
    /// are rejected with ORA-00942 at execution time via the alias name).
    /// Returns the table names and join specs, registering aliases.
    fn parse_from_sources(&mut self) -> (Vec<String>, Vec<JoinSpec>) {
        let mut tables = Vec::new();
        let mut joins: Vec<JoinSpec> = Vec::new();
        let (t0, a0, d0) = self.parse_table_source();
        if d0.is_some() {
            self.err.get_or_insert_with(|| "ORA-00942: derived tables are not supported in UPDATE FROM / DELETE USING".to_string());
        }
        if !t0.is_empty() {
            if let Some(a) = a0 { self.aliases.push((a, t0.clone())); }
            tables.push(t0);
        }
        loop {
            if self.eat_punct(',') {
                let (t, a, _d) = self.parse_table_source();
                if t.is_empty() { break; }
                if let Some(al) = a { self.aliases.push((al, t.clone())); }
                tables.push(t.clone());
                joins.push(JoinSpec { kind: "CROSS".into(), lhs_table: String::new(), lhs_col: String::new(), rhs_table: t, rhs_col: String::new(), on_expr: None });
                continue;
            }
            let kind = if self.eat_kw("CROSS") { self.eat_kw("JOIN"); "CROSS".to_string() }
                else if self.is_kw("INNER") || self.is_kw("LEFT") || self.is_kw("RIGHT") || self.is_kw("FULL") {
                    let k = self.ident(); self.eat_kw("OUTER"); self.eat_kw("JOIN"); k
                }
                else if self.eat_kw("JOIN") { "INNER".to_string() }
                else { break };
            let (rt, a, _d) = self.parse_table_source();
            if let Some(al) = a { self.aliases.push((al, rt.clone())); }
            tables.push(rt.clone());
            let mut lhs_col = String::new(); let mut rhs_col = String::new();
            let mut on_expr = None;
            if self.eat_kw("ON") {
                on_expr = Some(self.condition());
            } else if self.eat_kw("USING") {
                self.eat_punct('(');
                let mut using_cols = Vec::new();
                if !self.at_punct(')') {
                    loop { using_cols.push(self.ident()); if !self.eat_punct(',') { break; } }
                }
                self.eat_punct(')');
                if using_cols.len() == 1 {
                    lhs_col = using_cols[0].clone(); rhs_col = using_cols[0].clone();
                } else if using_cols.len() > 1 {
                    let left_owner = tables.get(tables.len() - 2).cloned().unwrap_or_default();
                    let mut exprs: Vec<Expr> = using_cols.iter().map(|c| Expr::Bin {
                        op: "=".into(),
                        left: Box::new(Expr::Col(format!("{}.{}", left_owner, c))),
                        right: Box::new(Expr::Col(format!("{}.{}", rt, c))),
                    }).collect();
                    let mut combined = exprs.remove(0);
                    for next in exprs { combined = Expr::Bin { op: "and".into(), left: Box::new(combined), right: Box::new(next) }; }
                    on_expr = Some(combined);
                }
            }
            joins.push(JoinSpec { kind, lhs_table: String::new(), lhs_col, rhs_table: rt, rhs_col, on_expr });
        }
        (tables, joins)
    }

    /// One SELECT plus any chained set operators (UNION/INTERSECT/MINUS/EXCEPT).
    pub(crate) fn parse_select_query(&mut self) -> Statement {
        let mut left = self.parse_query_primary(false);
        loop {
            let op = if self.eat_kw("UNION") { "UNION" }
                else if self.eat_kw("INTERSECT") { "INTERSECT" }
                else if self.eat_kw("MINUS") { "MINUS" }
                else if self.eat_kw("EXCEPT") { "EXCEPT" }
                else { break };
            let all = self.eat_kw("ALL");
            if !all { self.eat_kw("DISTINCT"); }
            let right = self.parse_query_primary(true);
            left = Statement::Compound { op: op.to_string(), all, left: Box::new(left), right: Box::new(right),
                order: Vec::new(), limit: None };
        }
        // A trailing ORDER BY after a lone parenthesized select belongs to it.
        if matches!(left, Statement::Select { .. }) && self.is_kw("ORDER") {
            let order = self.parse_order_keys();
            if let Statement::Select { order: so, limit: sl, .. } = &mut left {
                if so.is_empty() { *so = order; }
                if self.eat_kw("LIMIT") { *sl = Some(self.number()); }
            }
            return left;
        }
        // Preserve a parenthesized input's own sort and limit. A simple
        // result sort still fits the original durable Compound layout.
        if matches!(left, Statement::Compound { .. } | Statement::QueryTail { .. })
            && (self.is_kw("ORDER") || self.is_kw("OFFSET") || self.is_kw("LIMIT") || self.is_kw("FETCH"))
        {
            let ordered = self.is_kw("ORDER");
            let order = self.parse_order_keys();
            let (limit, offset, fetch_with_ties, fetch_percent) = self.parse_row_limit(ordered);
            if let Statement::Compound { order: keys, limit: count, .. } = &mut left {
                if keys.is_empty() && count.is_none() && offset.is_none() && !fetch_with_ties && !fetch_percent {
                    *keys = order;
                    *count = limit;
                    return left;
                }
            }
            return Statement::QueryTail {
                query: Box::new(left), order, limit, offset, fetch_with_ties, fetch_percent,
            };
        }
        left
    }

    /// A query primary: `(SELECT ...)` (possibly nested) or a plain SELECT.
    fn parse_query_primary(&mut self, set_operand: bool) -> Statement {
        if self.at_punct('(') && matches!(self.peek_at(1), Tok::Ident(s) if s == "SELECT" || s == "WITH") {
            self.next(); // (
            let inner = self.parse_select_query();
            self.eat_punct(')');
            inner
        } else {
            self.parse_select_body(set_operand).0
        }
    }

    fn parse_row_limit(&mut self, ordered: bool) -> (Option<i64>, Option<i64>, bool, bool) {
        let mut limit = None;
        let mut offset = None;
        let mut fetch_with_ties = false;
        if self.eat_kw("OFFSET") {
            offset = Some(self.number());
            self.eat_kw("ROW"); self.eat_kw("ROWS");
        }
        if self.eat_kw("LIMIT") { limit = Some(self.number()); }
        let mut fetch_percent = false;
        if self.eat_kw("FETCH") {
            self.eat_kw("FIRST"); self.eat_kw("NEXT");
            limit = Some(self.number());
            if self.eat_kw("PERCENT") { fetch_percent = true; }
            self.eat_kw("ROW"); self.eat_kw("ROWS");
            if self.eat_kw("WITH") { self.eat_kw("TIES"); fetch_with_ties = true; }
            else { self.eat_kw("ONLY"); }
        }
        (limit, offset, ordered && fetch_with_ties, fetch_percent)
    }

    /// `ORDER BY key [ASC|DESC] [NULLS FIRST|LAST] [, ...]` — shared by
    /// plain selects and compound-level ordering.
    fn parse_order_keys(&mut self) -> Vec<(String, bool, bool)> {
        let mut order = Vec::new();
        if self.eat_kw("ORDER") {
            self.eat_kw("BY");
            loop {
                let key = if let Tok::Number(n) = self.peek().clone() {
                    self.next();
                    Some(n.to_string())
                } else {
                    match self.condition() {
                        // Keep the owner and quoted spelling until ORDER BY binding.
                        Expr::Col(column) => Some(column),
                        Expr::Lit(_) => None, // constant across every input row
                        expression => Some(super::column_ref::quote(None, &default_col_name(&expression))),
                    }
                };
                let asc = if self.eat_kw("DESC") { false } else { self.eat_kw("ASC"); true };
                let nulls_first = if self.eat_kw("NULLS") {
                    if self.eat_kw("FIRST") { true } else { self.eat_kw("LAST"); false }
                } else { !asc };
                if let Some(key) = key { order.push((key, asc, nulls_first)); }
                if !self.eat_punct(',') { break; }
            }
        }
        order
    }

    /// `WITH name AS (query) [, ...] <main query>` — CTEs are attached to the
    /// main query as derived tables, materialized in definition order.
    /// Recursive CTEs are rejected (ORA-03235).
    fn parse_with(&mut self) -> Statement {
        self.next(); // WITH
        if self.eat_kw("RECURSIVE") {
            self.err.get_or_insert_with(|| "ORA-03235: recursive CTEs are not supported in this clone".to_string());
        }
        let mut derived: Vec<(String, Box<Statement>, Vec<String>)> = Vec::new();
        loop {
            let name = self.ident();
            let columns = self.parse_optional_column_list();
            self.eat_kw("AS");
            self.eat_punct('(');
            let query = self.parse_select_query();
            self.eat_punct(')');
            derived.push((name, Box::new(query), columns));
            if !self.eat_punct(',') { break; }
        }
        match self.parse_select_query() {
            Statement::Select { tables, joins, cols, select_exprs, where_expr, group_by, having, order, limit, distinct, for_update, derived: mut inner_derived, offset, fetch_with_ties, grouping_sets, fetch_percent, sample, connect_by, connect_start, connect_nocycle, pivot, model_rules } => {
                // WITH definitions are visible to inline views in the main query.
                derived.append(&mut inner_derived);
                Statement::Select { tables, joins, cols, select_exprs, where_expr, group_by, having, order, limit, distinct, for_update, derived, offset, fetch_with_ties, grouping_sets, fetch_percent, sample, connect_by, connect_start, connect_nocycle, pivot, model_rules }
            }
            other => other,
        }
    }

    /// One grouping element: a parenthesized composite `(e, e, ...)` or a
    /// single expression.
    fn parse_grouping_element(&mut self) -> Vec<Expr> {
        if self.at_punct('(') {
            self.next();
            let mut elements = Vec::new();
            if !self.at_punct(')') {
                loop { elements.push(self.condition()); if !self.eat_punct(',') { break; } }
            }
            self.eat_punct(')');
            elements
        } else {
            vec![self.condition()]
        }
    }

    /// Expand `GROUPING SETS (...)`, `ROLLUP (...)` and `CUBE (...)` into
    /// the explicit list of grouping sets (each a list of key expressions).
    fn parse_grouping_construct(&mut self) -> Vec<Vec<Expr>> {
        if self.eat_kw("GROUPING") {
            self.eat_kw("SETS");
            self.eat_punct('(');
            let mut sets = Vec::new();
            if !self.at_punct(')') {
                loop {
                    if self.at_punct('(') { sets.push(self.parse_grouping_element()); }
                    else { sets.push(vec![self.condition()]); }
                    if !self.eat_punct(',') { break; }
                }
            }
            self.eat_punct(')');
            return sets;
        }
        let is_rollup = self.eat_kw("ROLLUP");
        if !is_rollup { self.eat_kw("CUBE"); }
        self.eat_punct('(');
        let mut elements: Vec<Vec<Expr>> = Vec::new();
        if !self.at_punct(')') {
            loop {
                elements.push(self.parse_grouping_element());
                if !self.eat_punct(',') { break; }
            }
        }
        self.eat_punct(')');
        if is_rollup {
            // Prefix sets: (a,b,c), (a,b), (a), ()
            let mut sets = Vec::new();
            for take in (0..=elements.len()).rev() {
                sets.push(elements.iter().take(take).flat_map(|e| e.iter().cloned()).collect());
            }
            sets
        } else {
            // CUBE: every subset, largest first.
            let mut sets: Vec<Vec<Expr>> = Vec::new();
            for mask in (0..(1usize << elements.len())).rev() {
                let mut set = Vec::new();
                for (i, element) in elements.iter().enumerate() {
                    if mask & (1usize << i) != 0 { set.extend(element.iter().cloned()); }
                }
                sets.push(set);
            }
            sets
        }
    }

    /// `PIVOT (agg(arg) FOR col IN (v1, v2, ...))`.
    fn parse_pivot(&mut self) -> crate::sql::ast::PivotSpec {
        self.next(); // PIVOT
        self.eat_punct('(');
        let agg = self.ident();
        self.eat_punct('(');
        let agg_arg = if self.at_op("*") { self.next(); Expr::Lit(Value::Text("*".into())) } else { self.condition() };
        self.eat_punct(')');
        self.eat_kw("FOR");
        let for_col = self.ident();
        self.eat_kw("IN");
        self.eat_punct('(');
        let mut values = Vec::new();
        if !self.at_punct(')') {
            loop {
                values.push(match self.condition() {
                    Expr::Lit(v) => v,
                    other => Value::Text(other.to_string()),
                });
                if !self.eat_punct(',') { break; }
            }
        }
        self.eat_punct(')');
        self.eat_punct(')');
        crate::sql::ast::PivotSpec { unpivot: false, agg, agg_arg, for_col, values, name_col: String::new(), value_col: String::new(), include_nulls: false }
    }

    /// `UNPIVOT [INCLUDE|EXCLUDE NULLS] (value_col FOR name_col IN (c1, c2, ...))`.
    fn parse_unpivot(&mut self) -> crate::sql::ast::PivotSpec {
        self.next(); // UNPIVOT
        let mut include_nulls = false;
        if self.eat_kw("INCLUDE") { self.eat_kw("NULLS"); include_nulls = true; }
        else { self.eat_kw("EXCLUDE"); self.eat_kw("NULLS"); }
        self.eat_punct('(');
        let value_col = self.ident();
        self.eat_kw("FOR");
        let name_col = self.ident();
        self.eat_kw("IN");
        self.eat_punct('(');
        let mut values = Vec::new();
        if !self.at_punct(')') {
            loop { values.push(Value::Text(self.ident())); if !self.eat_punct(',') { break; } }
        }
        self.eat_punct(')');
        self.eat_punct(')');
        crate::sql::ast::PivotSpec { unpivot: true, agg: String::new(), agg_arg: Expr::Lit(Value::Null), for_col: String::new(), values, name_col, value_col, include_nulls }
    }

    /// Parse a SELECT and return any `INTO` targets found
    /// between the select list and `FROM` (PL/SQL `SELECT ... INTO`).
    pub(crate) fn parse_select_with_into(&mut self) -> (Statement, Option<Vec<String>>) {
        self.parse_select_body(false)
    }

    fn parse_select_body(&mut self, set_operand: bool) -> (Statement, Option<Vec<String>>) {
        let outer_aliases = std::mem::take(&mut self.aliases);
        self.next(); // SELECT
        let distinct = if self.eat_kw("DISTINCT") { true } else { self.eat_kw("ALL"); false };

        // ---- select list ----
        let mut cols: Vec<String> = Vec::new();
        let mut select_exprs: Vec<Expr> = Vec::new();
        if self.at_op("*") {
            self.next();
            cols.push("*".to_string());
        } else {
            loop {
                // table-qualified star: T.*
                if let Tok::Ident(t) = self.peek().clone() {
                    if self.peek_at(1) == &Tok::Punct('.') && matches!(self.peek_at(2), Tok::Op(o) if o == "*") {
                        self.next(); self.next(); self.next();
                        let t = self.resolve_alias(&t);
                        cols.push(format!("{}.*", t));
                        select_exprs.push(Expr::Col(format!("{}.*", t)));
                        if !self.eat_punct(',') { break; }
                        continue;
                    }
                }
                let e = self.condition();
                let mut name = default_col_name(&e);
                if self.eat_kw("AS") { name = self.ident(); }
                else if let Tok::Ident(s) = self.peek() { if !STOP_KWS.contains(&s.as_str()) { name = self.ident(); } }
                cols.push(name);
                select_exprs.push(e);
                if !self.eat_punct(',') { break; }
            }
        }

        // ---- FROM ----
        let mut tables: Vec<String> = Vec::new();
        let mut joins: Vec<JoinSpec> = Vec::new();
        let mut derived: Vec<(String, Box<Statement>, Vec<String>)> = Vec::new();
        let into_targets = if self.eat_kw("INTO") {
            let mut targets = Vec::new();
            loop { targets.push(self.ident()); if !self.eat_punct(',') { break; } }
            Some(targets)
        } else { None };
        let mut sample: Option<(i64, Option<i64>)> = None;
        if self.eat_kw("FROM") {
            let (t0, a0, d0) = self.parse_table_source();
            if let Some((alias, query, columns)) = d0 { derived.push((alias.clone(), Box::new(query), columns)); tables.push(alias); }
            else if !t0.is_empty() {
                if let Some(a) = a0 { self.aliases.push((a, t0.clone())); }
                tables.push(t0);
            }
            // `SAMPLE [BLOCK] n [SEED (k)]` / `TABLESAMPLE n` on the first source.
            if self.eat_kw("SAMPLE") || self.eat_kw("TABLESAMPLE") {
                self.eat_kw("BLOCK");
                let pct = self.number();
                let seed = if self.eat_kw("SEED") {
                    self.eat_punct('(');
                    let k = self.number();
                    self.eat_punct(')');
                    Some(k)
                } else { None };
                sample = Some((pct, seed));
            }
            loop {
                if self.eat_punct(',') {
                    let (t, a, d) = self.parse_table_source();
                    if let Some((alias, query, columns)) = d {
                        derived.push((alias.clone(), Box::new(query), columns));
                        tables.push(alias.clone());
                        joins.push(JoinSpec { kind: "CROSS".into(), lhs_table: String::new(), lhs_col: String::new(), rhs_table: alias, rhs_col: String::new(), on_expr: None });
                        continue;
                    }
                    if t.is_empty() { break; }
                    if let Some(al) = a { self.aliases.push((al, t.clone())); }
                    tables.push(t.clone());
                    joins.push(JoinSpec { kind: "CROSS".into(), lhs_table: String::new(), lhs_col: String::new(), rhs_table: t, rhs_col: String::new(), on_expr: None });
                    continue;
                }
                let kind = if self.eat_kw("CROSS") { self.eat_kw("JOIN"); "CROSS".to_string() }
                    else if self.eat_kw("NATURAL") {
                        let dir = if self.is_kw("LEFT") || self.is_kw("RIGHT") || self.is_kw("FULL") { self.ident() } else { String::new() };
                        self.eat_kw("OUTER"); self.eat_kw("JOIN");
                        format!("NATURAL{}", if dir.is_empty() { String::new() } else { format!("_{}", dir) })
                    }
                    else if self.is_kw("INNER") || self.is_kw("LEFT") || self.is_kw("RIGHT") || self.is_kw("FULL") {
                        let k = self.ident(); self.eat_kw("OUTER"); self.eat_kw("JOIN"); k
                    }
                    else if self.eat_kw("JOIN") { "INNER".to_string() }
                    else { break };
                let (rt, a, d) = self.parse_table_source();
                if let Some((alias, query, columns)) = d {
                    derived.push((alias.clone(), Box::new(query), columns));
                    tables.push(alias.clone());
                    joins.push(JoinSpec { kind, lhs_table: String::new(), lhs_col: String::new(), rhs_table: alias, rhs_col: String::new(), on_expr: None });
                    continue;
                }
                if let Some(al) = a { self.aliases.push((al, rt.clone())); }
                tables.push(rt.clone());
                let mut lhs_table = String::new(); let mut lhs_col = String::new(); let mut rhs_col = String::new();
                let mut on_expr = None;
                if self.eat_kw("ON") {
                    // General join condition: any boolean expression over the
                    // combined row (AND/OR, ranges, functions, ...).
                    on_expr = Some(self.condition());
                } else if self.eat_kw("USING") {
                    self.eat_punct('(');
                    let mut using_cols = Vec::new();
                    if !self.at_punct(')') {
                        loop { using_cols.push(self.ident()); if !self.eat_punct(',') { break; } }
                    }
                    self.eat_punct(')');
                    if using_cols.len() == 1 {
                        lhs_col = using_cols[0].clone(); rhs_col = using_cols[0].clone();
                    } else if using_cols.len() > 1 {
                        // Multi-column USING: AND of qualified equalities
                        // between the previous table and the new right table.
                        let left_owner = tables.iter().rev().nth(1).cloned().unwrap_or_default();
                        let mut exprs: Vec<Expr> = using_cols.iter().map(|c| Expr::Bin {
                            op: "=".into(),
                            left: Box::new(Expr::Col(format!("{}.{}", left_owner, c))),
                            right: Box::new(Expr::Col(format!("{}.{}", rt, c))),
                        }).collect();
                        let mut combined = exprs.remove(0);
                        for next in exprs { combined = Expr::Bin { op: "and".into(), left: Box::new(combined), right: Box::new(next) }; }
                        on_expr = Some(combined);
                    }
                }
                joins.push(JoinSpec { kind, lhs_table, lhs_col, rhs_table: rt, rhs_col, on_expr });
            }
        }
        if !self.aliases.is_empty() {
            for (label, expr) in cols.iter_mut().zip(&mut select_exprs) {
                let star = matches!(expr, Expr::Col(name) if name == label && name.ends_with(".*"));
                super::column_ref::bind_projection(expr, &self.aliases);
                if star {
                    if let Expr::Col(name) = expr { label.clone_from(name); }
                }
            }
        }
        if tables.is_empty() { tables.push("DUAL".to_string()); }
        let pivot = if self.is_kw("PIVOT") { Some(self.parse_pivot()) }
            else if self.is_kw("UNPIVOT") { Some(self.parse_unpivot()) }
            else { None };

        // ---- WHERE / GROUP BY / HAVING / ORDER BY / LIMIT / FETCH / FOR UPDATE ----
        let mut where_expr = self.opt_where();
        let mut connect_by: Option<Expr> = None;
        let mut connect_start: Option<Expr> = None;
        let mut connect_nocycle = false;
        loop {
            if self.eat_kw("CONNECT") {
                self.eat_kw("BY");
                if self.eat_kw("NOCYCLE") { connect_nocycle = true; }
                connect_by = Some(self.condition());
            } else if self.eat_kw("START") {
                self.eat_kw("WITH");
                connect_start = Some(self.condition());
            } else { break; }
        }
        let mut group_by = Vec::new();
        let mut grouping_sets: Vec<Vec<Expr>> = Vec::new();
        if self.eat_kw("GROUP") {
            self.eat_kw("BY");
            if self.is_kw("GROUPING") || self.is_kw("ROLLUP") || self.is_kw("CUBE") {
                grouping_sets = self.parse_grouping_construct();
            } else {
                loop { group_by.push(self.condition()); if !self.eat_punct(',') { break; } }
            }
        }
        let mut having = if self.eat_kw("HAVING") { Some(self.condition()) } else { None };
        // Bind FROM aliases to real table names in WHERE/GROUP BY/HAVING
        // (select expressions were bound above), so downstream planning
        // can match qualified references by table name.
        if !self.aliases.is_empty() {
            if let Some(w) = where_expr.as_mut() { super::column_ref::bind_projection(w, &self.aliases); }
            for g in group_by.iter_mut() { super::column_ref::bind_projection(g, &self.aliases); }
            for set in grouping_sets.iter_mut() { for g in set.iter_mut() { super::column_ref::bind_projection(g, &self.aliases); } }
            if let Some(h) = having.as_mut() { super::column_ref::bind_projection(h, &self.aliases); }
            if let Some(c) = connect_by.as_mut() { super::column_ref::bind_projection(c, &self.aliases); }
            if let Some(s) = connect_start.as_mut() { super::column_ref::bind_projection(s, &self.aliases); }
        }
        let mut model_rules: Vec<crate::sql::ast::ModelRule> = Vec::new();
        if self.eat_kw("MODEL") {
            if self.eat_kw("MAIN") { self.ident(); }
            self.eat_kw("IGNORE"); self.eat_kw("NAV");
            if self.eat_kw("RETURN") { self.ident(); self.eat_kw("ROWS"); }
            self.eat_kw("RULES");
            self.eat_kw("SEQUENTIAL"); self.eat_kw("ORDER");
            self.eat_kw("UPSERT"); self.eat_kw("UPDATE");
            self.eat_punct('(');
            if !self.at_punct(')') {
                loop {
                    let measure = self.ident();
                    self.eat_punct('[');
                    let mut dims = Vec::new();
                    if !self.at_punct(']') {
                        loop { dims.push(self.condition()); if !self.eat_punct(',') { break; } }
                    }
                    self.eat_punct(']');
                    self.eat_op("=");
                    let value = self.condition();
                    model_rules.push(crate::sql::ast::ModelRule { measure, dims, value });
                    if !self.eat_punct(',') { break; }
                }
            }
            self.eat_punct(')');
        }
        let ordered = self.is_kw("ORDER");
        let order = if set_operand { Vec::new() } else { self.parse_order_keys() };
        let (limit, offset, fetch_with_ties, fetch_percent) = if set_operand {
            (None, None, false, false)
        } else {
            self.parse_row_limit(ordered)
        };
        let for_update = if self.eat_kw("FOR") { self.eat_kw("UPDATE"); true } else { false };

        self.aliases = outer_aliases;
        (Statement::Select { tables, joins, cols, select_exprs, where_expr, group_by, having, order, limit, distinct, for_update, derived, offset, fetch_with_ties, grouping_sets, fetch_percent, sample, connect_by, connect_start, connect_nocycle, pivot, model_rules }, into_targets)
    }

    /// `CASE [base] WHEN v THEN r ... [ELSE r] END`.
    fn parse_case(&mut self) -> Expr {
        let base = if self.is_kw("WHEN") { None } else { Some(Box::new(self.condition())) };
        let mut whens = Vec::new();
        while self.eat_kw("WHEN") {
            let w = self.condition();
            self.eat_kw("THEN");
            let r = self.condition();
            whens.push((w, r));
        }
        let else_ = if self.eat_kw("ELSE") { Some(Box::new(self.condition())) } else { None };
        self.eat_kw("END");
        Expr::Case { base, whens, else_ }
    }

    /// Type name for CAST (uppercased; length/precision trailer skipped).
    fn column_type_name(&mut self) -> String {
        let name = self.ident();
        if self.at_punct('(') { self.skip_parens(); }
        name
    }

    /// A FROM source: plain table (name, optional alias) or a derived table
    /// `(SELECT ...) alias` — returns the derived query in the third slot.
    fn parse_table_source(&mut self) -> (String, Option<String>, Option<(String, Statement, Vec<String>)>) {
        self.eat_kw("LATERAL");
        if self.is_kw("TABLE") {
            self.next();
            self.eat_punct('(');
            let query = if matches!(self.peek(), Tok::Ident(s) if s == "SELECT" || s == "WITH") {
                if self.eat_kw("WITH") { self.parse_with() } else { self.parse_select_query() }
            } else {
                self.err.get_or_insert_with(|| "ORA-00942: TABLE() requires a subquery in this clone".to_string());
                Statement::Empty
            };
            self.eat_punct(')');
            let alias = if self.eat_kw("AS") { self.ident() } else { self.ident() };
            let columns = self.parse_optional_column_list();
            return (alias.clone(), None, Some((alias, query, columns)));
        }
        if self.at_punct('(') && matches!(self.peek_at(1), Tok::Ident(s) if s == "SELECT") {
            self.next(); // (
            let query = self.parse_select_query();
            self.eat_punct(')');
            let alias = if self.eat_kw("AS") { self.ident() } else { self.ident() };
            if alias.is_empty() {
                self.err.get_or_insert_with(|| "ORA-00918: missing alias for derived table".to_string());
            }
            let columns = self.parse_optional_column_list();
            return (alias.clone(), None, Some((alias, query, columns)));
        }
        let (name, alias) = self.table_ref();
        (name, alias, None)
    }

    /// Optional positional column-alias list `(c1, c2, ...)` after a
    /// derived-table alias, CTE name, or view name.
    fn parse_optional_column_list(&mut self) -> Vec<String> {
        if !self.at_punct('(') { return Vec::new(); }
        self.next();
        let mut columns = Vec::new();
        while !self.at_punct(')') {
            let name = self.ident();
            if name.is_empty() { break; }
            columns.push(name);
            if !self.eat_punct(',') { break; }
        }
        self.eat_punct(')');
        columns
    }

    /// table name + optional alias (AS e | e).
    fn table_ref(&mut self) -> (String, Option<String>) {
        let name = self.ident();
        if name.is_empty() { return (name, None); }
        if self.eat_kw("AS") { return (name, Some(self.ident())); }
        if let Tok::Ident(s) = self.peek() {
            if !STOP_KWS.contains(&s.as_str()) {
                let alias = self.ident();
                return (name, Some(alias));
            }
        }
        (name, None)
    }

    // ---- expressions: condition > or > and > not > predicate > additive > multiplicative > unary > atom ----

    pub fn condition(&mut self) -> Expr { self.or_expr() }

    fn or_expr(&mut self) -> Expr {
        let mut left = self.and_expr();
        while self.eat_kw("OR") { let right = self.and_expr(); left = Expr::Bin { op: "or".into(), left: Box::new(left), right: Box::new(right) }; }
        left
    }
    fn and_expr(&mut self) -> Expr {
        let mut left = self.not_expr();
        while self.eat_kw("AND") {
            // AND inside BETWEEN is consumed by parse_between, never reaches here.
            let right = self.not_expr();
            left = Expr::Bin { op: "and".into(), left: Box::new(left), right: Box::new(right) };
        }
        left
    }
    fn not_expr(&mut self) -> Expr {
        if self.eat_kw("NOT") { return Expr::Un { op: "not".into(), inner: Box::new(self.not_expr()) }; }
        self.predicate()
    }

    fn predicate(&mut self) -> Expr {
        if self.eat_kw("EXISTS") {
            self.eat_punct('(');
            let query = self.parse_select_query();
            self.eat_punct(')');
            return Expr::Exists(Box::new(query));
        }
        let mut left = self.additive();
        loop {
            // postfix NOT before IN / LIKE / BETWEEN
            if self.is_kw("NOT") && matches!(self.peek_at(1), Tok::Ident(s) if s == "IN" || s == "LIKE" || s == "BETWEEN") {
                self.next(); // consume NOT
                if self.eat_kw("IN") { left = self.parse_in(left, true); continue; }
                if self.eat_kw("LIKE") { left = self.parse_like(left, true); continue; }
                if self.eat_kw("BETWEEN") { left = self.parse_between(left, true); continue; }
                continue;
            }
            if self.is_kw("IN") { left = self.parse_in(left, false); continue; }
            if self.is_kw("LIKE") { left = self.parse_like(left, false); continue; }
            if self.is_kw("BETWEEN") { left = self.parse_between(left, false); continue; }
            if self.is_kw("IS") {
                self.next();
                let neg = self.eat_kw("NOT");
                if self.eat_kw("DISTINCT") {
                    self.eat_kw("FROM");
                    let right = self.additive();
                    left = Expr::DistinctFrom { left: Box::new(left), right: Box::new(right), negated: neg };
                } else {
                    self.eat_kw("NULL");
                    left = Expr::IsNull { expr: Box::new(left), negated: neg };
                }
                continue;
            }
            if matches!(self.peek(), Tok::Op(o) if matches!(o.as_str(), "=" | "!=" | "<>" | "<" | ">" | "<=" | ">=" | "==")) {
                let op = match self.next() { Tok::Op(o) => o, _ => break };
                let op = if op == "==" { "=".to_string() } else { op };
                let quantified_all = if self.eat_kw("ALL") { Some(true) }
                    else if self.eat_kw("ANY") || self.eat_kw("SOME") { Some(false) } else { None };
                if let Some(all) = quantified_all {
                    self.eat_punct('(');
                    let query = self.parse_select_query();
                    self.eat_punct(')');
                    left = Expr::Quantified { op, left: Box::new(left), subquery: Box::new(query), all };
                    continue;
                }
                let right = self.additive();
                left = Expr::Bin { op, left: Box::new(left), right: Box::new(right) };
                continue;
            }
            break;
        }
        left
    }

    fn parse_in(&mut self, left: Expr, negated: bool) -> Expr {
        self.eat_kw("IN");
        self.eat_punct('(');
        if self.is_kw("SELECT") {
            let query = self.parse_select_query();
            self.eat_punct(')');
            return Expr::InSubquery { expr: Box::new(left), subquery: Box::new(query), negated };
        }
        let mut list = Vec::new();
        if !self.at_punct(')') { loop { list.push(self.additive()); if !self.eat_punct(',') { break; } } }
        self.eat_punct(')');
        Expr::In { expr: Box::new(left), list, negated }
    }

    fn parse_like(&mut self, left: Expr, negated: bool) -> Expr {
        self.eat_kw("LIKE");
        let pattern = self.additive();
        let escape = if self.eat_kw("ESCAPE") { Some(Box::new(self.additive())) } else { None };
        Expr::Like { expr: Box::new(left), pattern: Box::new(pattern), escape, negated }
    }

    fn parse_between(&mut self, left: Expr, negated: bool) -> Expr {
        self.eat_kw("BETWEEN");
        let lo = self.additive();
        self.eat_kw("AND");
        let hi = self.additive();
        Expr::Between { expr: Box::new(left), lo: Box::new(lo), hi: Box::new(hi), negated }
    }

    fn additive(&mut self) -> Expr {
        let mut left = self.multiplicative();
        while matches!(self.peek(), Tok::Op(o) if o == "+" || o == "-" || o == "||") {
            let op = match self.next() { Tok::Op(o) => o, _ => break };
            let right = self.multiplicative();
            left = Expr::Bin { op, left: Box::new(left), right: Box::new(right) };
        }
        left
    }
    fn multiplicative(&mut self) -> Expr {
        let mut left = self.unary();
        while matches!(self.peek(), Tok::Op(o) if o == "*" || o == "/" || o == "%" || o == "**") {
            let op = match self.next() { Tok::Op(o) => o, _ => break };
            let right = self.unary();
            left = Expr::Bin { op, left: Box::new(left), right: Box::new(right) };
        }
        left
    }
    fn unary(&mut self) -> Expr {
        if self.is_kw("PRIOR") {
            self.next();
            return Expr::Prior(Box::new(self.unary()));
        }
        if self.at_op("-") || self.at_op("+") {
            let op = match self.next() { Tok::Op(o) => o, _ => String::new() };
            return Expr::Un { op, inner: Box::new(self.unary()) };
        }
        self.atom()
    }

    fn qualified_column(&mut self, owner: String) -> Expr {
        let name = match self.next() {
            Tok::QuotedIdent(name) => {
                let owner = self.resolve_alias(&owner);
                return Expr::Col(super::column_ref::quote(Some(&owner), &name));
            }
            Tok::Ident(name) if name == "NEXTVAL" || name == "CURRVAL" => {
                return Expr::Call { name, args: vec![Expr::Col(owner)], distinct: false };
            }
            Tok::Ident(name) => name,
            _ => return Expr::Col(owner),
        };
        let owner = self.resolve_alias(&owner);
        Expr::Col(format!("{owner}.{name}"))
    }

    fn atom(&mut self) -> Expr {
        match self.next() {
            Tok::Number(n) => Expr::Lit(Value::Int(n)),
            Tok::Float(f) => Expr::Lit(Value::Float(f)),
            Tok::Str(s) => Expr::Lit(Value::Text(s)),
            Tok::QuotedIdent(name) if self.eat_punct('.') => self.qualified_column(name),
            Tok::QuotedIdent(name) => Expr::Col(super::column_ref::quote(None, &name)),
            Tok::Ident(s) => {
                if s == "CASE" { return self.parse_case(); }
                if s == "CAST" && self.at_punct('(') {
                    self.next();
                    let inner = self.condition();
                    self.eat_kw("AS");
                    let ty = self.column_type_name();
                    self.eat_punct(')');
                    return Expr::Cast { expr: Box::new(inner), ty };
                }
                if s == "NULL" { return Expr::Lit(Value::Null); }
                if s == "TRUE" { return Expr::Lit(Value::Bool(true)); }
                if s == "FALSE" { return Expr::Lit(Value::Bool(false)); }
                if s == "SYSDATE" || s == "CURRENT_DATE" || s == "CURRENT_TIMESTAMP" {
                    return Expr::Call { name: s, args: vec![], distinct: false };
                }
                // DATE / TIMESTAMP literal: DATE '2024-01-15'
                if (s == "DATE" || s == "TIMESTAMP") && matches!(self.peek(), Tok::Str(_)) {
                    if let Tok::Str(v) = self.next() {
                        let date_part = v.split([' ', 'T']).next().unwrap_or("");
                        let valid = {
                            let parts: Vec<&str> = date_part.split('-').collect();
                            parts.len() == 3
                                && parts[0].len() == 4 && parts[0].chars().all(|c| c.is_ascii_digit())
                                && parts[1].len() == 2 && parts[1].chars().all(|c| c.is_ascii_digit())
                                && parts[2].len() == 2 && parts[2].chars().all(|c| c.is_ascii_digit())
                                && (1..=12).contains(&parts[1].parse::<u32>().unwrap_or(0))
                                && (1..=31).contains(&parts[2].parse::<u32>().unwrap_or(0))
                        };
                        if !valid {
                            self.err.get_or_insert_with(|| format!("ORA-01847: day of month must be between 1 and last day of month (bad {} literal '{}')", s, v));
                        }
                        return Expr::Lit(Value::Text(v));
                    }
                }
                // EXTRACT(part FROM expr): the field name is not an
                // expression, so it is parsed as a literal part tag.
                if s == "EXTRACT" && self.at_punct('(') {
                    self.next();
                    let part = match self.next() { Tok::Ident(n) => n.to_uppercase(), _ => String::new() };
                    self.eat_kw("FROM");
                    let inner = self.condition();
                    self.eat_punct(')');
                    return Expr::Call { name: "EXTRACT".into(), args: vec![Expr::Lit(Value::Text(part)), inner], distinct: false };
                }
                // INTERVAL '90' DAY (3) / INTERVAL '1' YEAR — date
                // interval; the optional precision is accepted and
                // ignored (TPC-H uses (3) for DAY intervals).
                if s == "INTERVAL" && matches!(self.peek(), Tok::Str(_)) {
                    if let Tok::Str(v) = self.next() {
                        let value: i64 = v.trim().parse().unwrap_or(0);
                        let unit = match self.next() {
                            Tok::Ident(u) => u.to_uppercase(), _ => String::new(),
                        };
                        if self.at_punct('(') { // precision, e.g. (3)
                            self.next();
                            if let Tok::Number(_) = self.next() {}
                            self.eat_punct(')');
                        }
                        return Expr::Interval { value, unit };
                    }
                }
                // SUBSTRING(x FROM a FOR b) — SQL standard form.
                if s == "SUBSTRING" && self.at_punct('(') {
                    self.next();
                    let source = self.condition();
                    self.eat_kw("FROM");
                    let start = self.condition();
                    let mut args = vec![source, start];
                    if self.eat_kw("FOR") { args.push(self.condition()); }
                    self.eat_punct(')');
                    return Expr::Call { name: "SUBSTR".into(), args, distinct: false };
                }
                if self.at_punct('(') {
                    self.next();
                    let distinct = self.eat_kw("DISTINCT");
                    let mut args = Vec::new();
                    if !self.at_punct(')') {
                        loop {
                            if self.at_op("*") { self.next(); args.push(Expr::Lit(Value::Text("*".into()))); }
                            else { args.push(self.condition()); }
                            if !self.eat_punct(',') { break; }
                        }
                    }
                    self.eat_punct(')');
                    if !KNOWN_FUNCTIONS.contains(&s.as_str())
                        && !self.in_plsql_context()
                        && !crate::sql::plsql::is_known_routine_name(&s)
                    {
                        self.err.get_or_insert_with(|| format!("ORA-00904: invalid identifier: {}", s));
                    }
                    if self.eat_kw("OVER") {
                        self.eat_punct('(');
                        let mut partition_by = Vec::new();
                        let mut order_by = Vec::new();
                        if self.eat_kw("PARTITION") { self.eat_kw("BY"); loop { partition_by.push(self.condition()); if !self.eat_punct(',') { break; } } }
                        if self.eat_kw("ORDER") { self.eat_kw("BY"); loop {
                            let e = self.condition();
                            let asc = if self.eat_kw("DESC") { false } else { self.eat_kw("ASC"); true };
                            order_by.push((e, asc));
                            if !self.eat_punct(',') { break; }
                        } }
                        // Frame clauses (ROWS/RANGE ...) are parsed and ignored.
                        if self.is_kw("ROWS") || self.is_kw("RANGE") { self.skip_until_comma_or_paren(); }
                        self.eat_punct(')');
                        return Expr::Window { func: s, args, partition_by, order_by };
                    }
                    return Expr::Call { name: s, args, distinct };
                }
                if self.at_op("%") {
                    self.next();
                    if let Tok::Ident(attr) = self.next() {
                        // Cursor / SQL attributes: c%ISOPEN, c%FOUND,
                        // SQL%ROWCOUNT, ... Interpreted by the PL/SQL
                        // evaluator; plain SQL evaluation yields NULL.
                        return Expr::Call {
                            name: "PL_ATTRIBUTE".into(),
                            args: vec![Expr::Col(s), Expr::Lit(Value::Text(attr))],
                            distinct: false,
                        };
                    }
                    return Expr::Col(s);
                }
                if self.eat_punct('.') {
                    return self.qualified_column(s);
                }
                Expr::Col(s)
            }
            Tok::Punct(':') => match self.next() {
                Tok::Ident(n) | Tok::QuotedIdent(n) => Expr::Bind(n),
                _ => Expr::Lit(Value::Null),
            },
            Tok::Punct('?') => Expr::Bind("?".to_string()),
            Tok::Punct('(') => {
                if self.is_kw("SELECT") {
                    let query = self.parse_select_query();
                    self.eat_punct(')');
                    return Expr::Subquery(Box::new(query));
                }
                let e = self.condition();
                self.eat_punct(')');
                e
            }
            _ => Expr::Lit(Value::Null),
        }
    }
}

/// Default output column name for a select item (Oracle shows the bare column
/// name for `T.COL`, the literal text for literals, and the call form for funcs).
fn default_col_name(e: &Expr) -> String {
    match e {
        Expr::Col(c) => super::column_ref::ColumnRef::parse(c).name.into_owned(),
        Expr::Lit(v) => v.to_text(),
        other => other.to_string(),
    }
}
