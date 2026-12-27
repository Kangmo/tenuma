// plsql.rs — PL/SQL subset: anonymous blocks, stored procedures and
// functions, cursors, and exception handling.
//
// Parsing lives in the free functions below (they drive the shared SQL
// `Parser` so embedded expressions and queries reuse the SQL grammar).
// Execution is a tree-walking interpreter (`PlExecutor`) over the SQL
// store: embedded DML runs through the normal `exec_stmt` path after
// variable substitution, and `SELECT INTO` / cursors run through
// `mlir::select_rows`. Variable references are resolved by the
// interpreter before builtin functions see them, so the existing
// scalar-function machinery is reused unchanged.
use super::ast::{Expr, Statement, Value};
use super::parser::Parser;
use super::{cast_value, cmp_val, eval_bin, eval_call, eval_un, like_match, truthy, RowCtx};
use crate::store::Store;
use std::collections::{HashMap, HashSet};

pub const MAX_LOOP_ITERATIONS: i64 = 100_000;
pub const MAX_CALL_DEPTH: usize = 64;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum PlParamMode { In, Out, InOut }

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct PlParam {
    pub name: String,
    pub mode: PlParamMode,
    pub ty: String,
    pub default: Option<Expr>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub enum PlDeclKind {
    Variable,
    Exception,
    Cursor,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct PlDeclaration {
    pub name: String,
    pub kind: PlDeclKind,
    pub ty: String,
    pub is_constant: bool,
    pub default: Option<Expr>,
    pub cursor_query: Option<Box<Statement>>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub enum PlStmt {
    Assign { target: String, value: Expr },
    Sql(Statement),
    SelectInto { query: Box<Statement>, targets: Vec<String> },
    If { branches: Vec<(Expr, Vec<PlStmt>)>, else_body: Option<Vec<PlStmt>> },
    Case { selector: Option<Expr>, branches: Vec<(Expr, Vec<PlStmt>)>, else_body: Option<Vec<PlStmt>> },
    Loop { body: Vec<PlStmt> },
    While { condition: Expr, body: Vec<PlStmt> },
    For { variable: String, low: Expr, high: Expr, reverse: bool, body: Vec<PlStmt> },
    Exit { condition: Option<Expr> },
    Null,
    Return(Option<Expr>),
    Raise(Option<String>),
    PutLine(Expr),
    Call { name: String, args: Vec<Expr> },
    Block(Box<PlBlock>),
    OpenCursor(String),
    FetchCursor { cursor: String, targets: Vec<String> },
    CloseCursor(String),
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct PlHandler {
    pub names: Vec<String>,
    pub body: Vec<PlStmt>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct PlBlock {
    pub declarations: Vec<PlDeclaration>,
    pub body: Vec<PlStmt>,
    pub handlers: Vec<PlHandler>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone)]
pub struct PlRoutine {
    pub name: String,
    pub is_function: bool,
    pub params: Vec<PlParam>,
    pub return_type: Option<String>,
    pub block: PlBlock,
}

// ---------------------------------------------------------------------------
// Routine-name registry (parser side)
//
// The SQL parser rejects unknown function names with ORA-00904. A
// routine created earlier in the same session (thread) is registered
// here so later parses accept calls to it. PL/SQL bodies are parsed
// with the PL/SQL context flag instead, which also allows the names.
// ---------------------------------------------------------------------------

thread_local! {
    static ROUTINE_NAMES: std::cell::RefCell<HashSet<String>> =
        std::cell::RefCell::new(HashSet::new());
}

pub(crate) fn restore_routine_names(routines: &[PlRoutine]) {
    ROUTINE_NAMES.with(|names| {
        *names.borrow_mut() = routines.iter().map(|r| r.name.to_uppercase()).collect();
    });
}

pub fn register_routine_name(name: &str) {
    ROUTINE_NAMES.with(|names| { names.borrow_mut().insert(name.to_uppercase()); });
}

pub fn is_known_routine_name(name: &str) -> bool {
    ROUTINE_NAMES.with(|names| names.borrow().contains(&name.to_uppercase()))
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

pub fn parse_pl_block_statement(parser: &mut Parser) -> Statement {
    Statement::PlBlock(Box::new(parse_pl_block(parser)))
}

pub fn parse_create_routine(parser: &mut Parser) -> Statement {
    let is_function = parser.eat_kw("FUNCTION");
    if !is_function { parser.eat_kw("PROCEDURE"); }
    let name = parser.ident();
    let mut params = Vec::new();
    if parser.eat_punct('(') {
        while !parser.at_punct(')') && !matches!(parser.peek(), super::lexer::Tok::Eof) {
            params.push(parse_pl_param(parser));
            if !parser.eat_punct(',') { break; }
        }
        parser.eat_punct(')');
    }
    let return_type = if is_function && parser.eat_kw("RETURN") {
        Some(parse_pl_type(parser))
    } else { None };
    parser.eat_kw("IS");
    parser.eat_kw("AS");
    let block = parse_pl_block(parser);
    parser.eat_punct(';');
    Statement::CreateRoutine(Box::new(PlRoutine { name, is_function, params, return_type, block }))
}

fn parse_pl_param(parser: &mut Parser) -> PlParam {
    let name = parser.ident();
    let mode = if parser.eat_kw("IN") {
        if parser.eat_kw("OUT") { PlParamMode::InOut } else { PlParamMode::In }
    } else if parser.eat_kw("OUT") {
        PlParamMode::Out
    } else {
        PlParamMode::In
    };
    let ty = parse_pl_type(parser);
    let default = if parser.eat_op(":=") || parser.eat_kw("DEFAULT") {
        Some(parser.condition())
    } else { None };
    PlParam { name, mode, ty, default }
}

fn parse_pl_type(parser: &mut Parser) -> String {
    let base = parser.ident();
    if base.is_empty() { return String::new(); }
    if parser.at_punct('(') { parser.skip_parens(); }
    if parser.at_op("%") {
        parser.next();
        let suffix = parser.ident();
        return format!("{}%{}", base, suffix);
    }
    base
}

fn parse_pl_block(parser: &mut Parser) -> PlBlock {
    let previous_context = parser.in_plsql_context();
    parser.set_plsql_context(true);
    // A routine body may carry a bare declaration section without the
    // DECLARE keyword (CREATE ... IS v NUMBER; BEGIN ...).
    let declarations = if parser.eat_kw("DECLARE") || !parser.is_kw("BEGIN") {
        parse_declarations(parser)
    } else {
        Vec::new()
    };
    parser.eat_kw("BEGIN");
    let body = parse_pl_statements(parser, &["EXCEPTION", "END"]);
    let handlers = if parser.eat_kw("EXCEPTION") { parse_handlers(parser) } else { Vec::new() };
    parser.eat_kw("END");
    eat_optional_block_label(parser);
    parser.eat_punct(';');
    parser.set_plsql_context(previous_context);
    PlBlock { declarations, body, handlers }
}

fn eat_optional_block_label(parser: &mut Parser) {
    // `END my_block;` — a label is an identifier followed by `;` or EOF.
    if matches!(parser.peek(), super::lexer::Tok::Ident(_))
        && matches!(parser.peek_at(1), super::lexer::Tok::Punct(';') | super::lexer::Tok::Eof)
    {
        parser.next();
    }
}

fn parse_declarations(parser: &mut Parser) -> Vec<PlDeclaration> {
    let mut declarations = Vec::new();
    while !parser.is_kw("BEGIN") && !matches!(parser.peek(), super::lexer::Tok::Eof) {
        let name = parser.ident();
        if name.is_empty() {
            if !parser.eat_punct(';') { parser.next(); }
            continue;
        }
        if name == "TYPE" {
            skip_to_semicolon(parser);
            continue;
        }
        if parser.eat_kw("EXCEPTION") {
            parser.eat_punct(';');
            declarations.push(PlDeclaration {
                name, kind: PlDeclKind::Exception, ty: String::new(),
                is_constant: false, default: None, cursor_query: None,
            });
            continue;
        }
        if parser.eat_kw("CURSOR") {
            if parser.at_punct('(') { parser.skip_parens(); }
            parser.eat_kw("IS");
            let query = parser.parse_select_query();
            parser.eat_punct(';');
            declarations.push(PlDeclaration {
                name, kind: PlDeclKind::Cursor, ty: String::new(),
                is_constant: false, default: None, cursor_query: Some(Box::new(query)),
            });
            continue;
        }
        let mut is_constant = parser.eat_kw("CONSTANT");
        let ty = parse_pl_type(parser);
        let mut default = None;
        loop {
            if parser.eat_kw("CONSTANT") {
                is_constant = true;
            } else if parser.eat_kw("NOT") {
                parser.eat_kw("NULL");
            } else if parser.eat_kw("NULL") {
            } else if parser.eat_op(":=") {
                default = Some(parser.condition());
            } else if parser.eat_kw("DEFAULT") {
                default = Some(parser.condition());
            } else { break; }
        }
        parser.eat_punct(';');
        declarations.push(PlDeclaration {
            name, kind: PlDeclKind::Variable, ty, is_constant,
            default, cursor_query: None,
        });
    }
    declarations
}

fn skip_to_semicolon(parser: &mut Parser) {
    while !matches!(parser.peek(), super::lexer::Tok::Eof) {
        if parser.eat_punct(';') { break; }
        parser.next();
    }
}

fn parse_pl_statements(parser: &mut Parser, stop_keywords: &[&str]) -> Vec<PlStmt> {
    let mut statements = Vec::new();
    loop {
        if matches!(parser.peek(), super::lexer::Tok::Eof) { break; }
        if stop_keywords.iter().any(|keyword| parser.is_kw(keyword)) { break; }
        if let Some(statement) = parse_pl_statement(parser) { statements.push(statement); }
    }
    statements
}

fn parse_pl_statement(parser: &mut Parser) -> Option<PlStmt> {
    if parser.eat_punct(';') { return None; }
    if parser.is_kw("BEGIN") || parser.is_kw("DECLARE") {
        return Some(PlStmt::Block(Box::new(parse_pl_block(parser))));
    }
    if parser.is_kw("IF") { return Some(parse_if(parser)); }
    if parser.is_kw("CASE") { return Some(parse_case_statement(parser)); }
    if parser.is_kw("LOOP") {
        parser.next();
        let body = parse_pl_statements(parser, &["END"]);
        parser.eat_kw("END");
        parser.eat_kw("LOOP");
        parser.eat_punct(';');
        return Some(PlStmt::Loop { body });
    }
    if parser.is_kw("WHILE") {
        parser.next();
        let condition = parser.condition();
        parser.eat_kw("LOOP");
        let body = parse_pl_statements(parser, &["END"]);
        parser.eat_kw("END");
        parser.eat_kw("LOOP");
        parser.eat_punct(';');
        return Some(PlStmt::While { condition, body });
    }
    if parser.is_kw("FOR") { return Some(parse_for_loop(parser)); }
    if parser.is_kw("EXIT") {
        parser.next();
        let condition = if parser.eat_kw("WHEN") { Some(parser.condition()) } else { None };
        parser.eat_punct(';');
        return Some(PlStmt::Exit { condition });
    }
    if parser.is_kw("NULL") {
        parser.next();
        parser.eat_punct(';');
        return Some(PlStmt::Null);
    }
    if parser.is_kw("RETURN") {
        parser.next();
        let value = if parser.at_punct(';') { None } else { Some(parser.condition()) };
        parser.eat_punct(';');
        return Some(PlStmt::Return(value));
    }
    if parser.is_kw("RAISE") {
        parser.next();
        let name = if matches!(parser.peek(), super::lexer::Tok::Ident(_)) { Some(parser.ident()) } else { None };
        parser.eat_punct(';');
        return Some(PlStmt::Raise(name));
    }
    if parser.is_kw("COMMIT") {
        parser.next();
        parser.eat_punct(';');
        return Some(PlStmt::Sql(Statement::Commit));
    }
    if parser.is_kw("ROLLBACK") {
        parser.next();
        let statement = if parser.eat_kw("TO") {
            parser.eat_kw("SAVEPOINT");
            Statement::RollbackTo(parser.ident())
        } else { Statement::Rollback };
        parser.eat_punct(';');
        return Some(PlStmt::Sql(statement));
    }
    if parser.is_kw("SELECT") {
        let (query, into_targets) = parser.parse_select_with_into();
        parser.eat_punct(';');
        return Some(match into_targets {
            Some(targets) => PlStmt::SelectInto { query: Box::new(query), targets },
            None => PlStmt::Sql(query),
        });
    }
    if matches!(parser.peek(), super::lexer::Tok::Ident(s)
        if s == "INSERT" || s == "UPDATE" || s == "DELETE" || s == "MERGE" || s == "WITH")
    {
        let statement = parser.parse_stmt();
        parser.eat_punct(';');
        return Some(PlStmt::Sql(statement));
    }
    if parser.is_kw("OPEN") {
        parser.next();
        let name = parser.ident();
        parser.eat_punct(';');
        return Some(PlStmt::OpenCursor(name));
    }
    if parser.is_kw("CLOSE") {
        parser.next();
        let name = parser.ident();
        parser.eat_punct(';');
        return Some(PlStmt::CloseCursor(name));
    }
    if parser.is_kw("FETCH") {
        parser.next();
        let cursor = parser.ident();
        parser.eat_kw("INTO");
        let mut targets = Vec::new();
        loop { targets.push(parser.ident()); if !parser.eat_punct(',') { break; } }
        parser.eat_punct(';');
        return Some(PlStmt::FetchCursor { cursor, targets });
    }
    if parser.is_kw("CALL") {
        parser.next();
        let name = parser.ident();
        let args = parse_call_arguments(parser);
        parser.eat_punct(';');
        return Some(PlStmt::Call { name, args });
    }
    parse_identifier_statement(parser)
}

fn parse_if(parser: &mut Parser) -> PlStmt {
    parser.next(); // IF
    let mut branches = Vec::new();
    loop {
        let condition = parser.condition();
        parser.eat_kw("THEN");
        let body = parse_pl_statements(parser, &["ELSIF", "ELSE", "END"]);
        branches.push((condition, body));
        if !parser.eat_kw("ELSIF") { break; }
    }
    let else_body = if parser.eat_kw("ELSE") {
        Some(parse_pl_statements(parser, &["END"]))
    } else { None };
    parser.eat_kw("END");
    parser.eat_kw("IF");
    parser.eat_punct(';');
    PlStmt::If { branches, else_body }
}

fn parse_case_statement(parser: &mut Parser) -> PlStmt {
    parser.next(); // CASE
    let selector = if parser.is_kw("WHEN") {
        None
    } else {
        Some(parser.condition())
    };
    let mut branches = Vec::new();
    while parser.eat_kw("WHEN") {
        let when_expression = parser.condition();
        parser.eat_kw("THEN");
        let body = parse_pl_statements(parser, &["WHEN", "ELSE", "END"]);
        branches.push((when_expression, body));
    }
    let else_body = if parser.eat_kw("ELSE") {
        Some(parse_pl_statements(parser, &["END"]))
    } else {
        None
    };
    parser.eat_kw("END");
    parser.eat_kw("CASE");
    parser.eat_punct(';');
    PlStmt::Case { selector, branches, else_body }
}

fn parse_for_loop(parser: &mut Parser) -> PlStmt {
    parser.next(); // FOR
    let variable = parser.ident();
    parser.eat_kw("IN");
    let reverse = parser.eat_kw("REVERSE");
    let low = parser.condition();
    parser.eat_op("..");
    let high = parser.condition();
    parser.eat_kw("LOOP");
    let body = parse_pl_statements(parser, &["END"]);
    parser.eat_kw("END");
    parser.eat_kw("LOOP");
    parser.eat_punct(';');
    PlStmt::For { variable, low, high, reverse, body }
}

fn parse_handlers(parser: &mut Parser) -> Vec<PlHandler> {
    let mut handlers = Vec::new();
    while parser.eat_kw("WHEN") {
        let mut names = Vec::new();
        loop {
            names.push(parser.ident());
            if !parser.eat_kw("OR") { break; }
        }
        parser.eat_kw("THEN");
        let body = parse_pl_statements(parser, &["WHEN", "END"]);
        handlers.push(PlHandler { names, body });
    }
    handlers
}

fn parse_call_arguments(parser: &mut Parser) -> Vec<Expr> {
    let mut args = Vec::new();
    if parser.eat_punct('(') {
        if !parser.at_punct(')') {
            loop { args.push(parser.condition()); if !parser.eat_punct(',') { break; } }
        }
        parser.eat_punct(')');
    }
    args
}

fn parse_identifier_statement(parser: &mut Parser) -> Option<PlStmt> {
    let first = match parser.peek().clone() {
        super::lexer::Tok::Ident(name) => name,
        _ => {
            skip_to_semicolon(parser);
            return None;
        }
    };
    if matches!(parser.peek_at(1), super::lexer::Tok::Op(op) if op == ":=") {
        parser.next();
        parser.eat_op(":=");
        let value = parser.condition();
        parser.eat_punct(';');
        return Some(PlStmt::Assign { target: first, value });
    }
    if matches!(parser.peek_at(1), super::lexer::Tok::Punct('(')) {
        parser.next();
        let args = parse_call_arguments(parser);
        parser.eat_punct(';');
        return Some(PlStmt::Call { name: first, args });
    }
    if matches!(parser.peek_at(1), super::lexer::Tok::Punct('.')) {
        parser.next(); // first
        parser.next(); // .
        let second = parser.ident();
        if matches!(parser.peek(), super::lexer::Tok::Punct('(')) {
            let args = parse_call_arguments(parser);
            parser.eat_punct(';');
            if first == "DBMS_OUTPUT" && (second == "PUT_LINE" || second == "PUT") {
                return Some(match args.into_iter().next() {
                    Some(value) => PlStmt::PutLine(value),
                    None => PlStmt::Null,
                });
            }
            return Some(PlStmt::Call { name: format!("{}.{}", first, second), args });
        }
    }
    skip_to_semicolon(parser);
    Some(PlStmt::Sql(Statement::Error(format!("ORA-00900: invalid PL/SQL statement ({})", first))))
}

// ---------------------------------------------------------------------------
// Exceptions and control flow
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct PlException {
    pub name: String,
    pub message: String,
}

impl PlException {
    pub fn new(name: &str, message: impl Into<String>) -> Self {
        PlException { name: name.to_uppercase(), message: message.into() }
    }

    pub fn from_ora_message(message: &str) -> Self {
        PlException { name: "ORA_ERROR".to_string(), message: message.to_string() }
    }

    pub fn to_ora_string(&self) -> String {
        match self.name.as_str() {
            "NO_DATA_FOUND" => "ORA-01403: no data found".to_string(),
            "TOO_MANY_ROWS" => "ORA-01422: exact fetch returns more than requested number of rows".to_string(),
            "ZERO_DIVIDE" => "ORA-01476: divisor is equal to zero".to_string(),
            "VALUE_ERROR" => "ORA-06502: PL/SQL: numeric or value error".to_string(),
            "INVALID_CURSOR" => "ORA-01001: invalid cursor".to_string(),
            "CURSOR_ALREADY_OPEN" => "ORA-06511: PL/SQL: cursor already open".to_string(),
            "PROCEDURE_DOES_NOT_EXIST" => "ORA-04042: procedure or function does not exist".to_string(),
            "DUP_VAL_ON_INDEX" => "ORA-00001: unique constraint violated".to_string(),
            "ORA_ERROR" => self.message.clone(),
            _ if self.message.is_empty() => format!("ORA-06510: PL/SQL: unhandled user-defined exception ({})", self.name),
            _ => format!("ORA-06510: PL/SQL: unhandled user-defined exception ({})", self.name),
        }
    }

    fn matches_handler(&self, handler: &PlHandler) -> bool {
        handler.names.iter().any(|name| name == "OTHERS" || name.eq_ignore_ascii_case(&self.name))
    }
}

#[derive(Debug, Clone)]
enum PlFlow {
    Normal,
    Return(Option<Value>),
    ExitLoop,
}

// ---------------------------------------------------------------------------
// Variable environment (scope chain)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct PlVariable {
    value: Value,
    is_constant: bool,
}

#[derive(Default)]
struct PlEnv {
    frames: Vec<HashMap<String, PlVariable>>,
}

impl PlEnv {
    fn new() -> Self { PlEnv { frames: Vec::new() } }

    fn push_frame(&mut self) { self.frames.push(HashMap::new()); }
    fn pop_frame(&mut self) { self.frames.pop(); }

    fn declare(&mut self, name: &str, value: Value, is_constant: bool) {
        let frame = self.frames.last_mut().expect("scope frame missing");
        frame.insert(name.to_uppercase(), PlVariable { value, is_constant });
    }

    fn lookup(&self, name: &str) -> Option<Value> {
        for frame in self.frames.iter().rev() {
            if let Some(variable) = frame.get(&name.to_uppercase()) { return Some(variable.value.clone()); }
        }
        None
    }

    fn has_variable(&self, name: &str) -> bool {
        self.frames.iter().rev().any(|frame| frame.contains_key(&name.to_uppercase()))
    }

    fn assign(&mut self, name: &str, value: Value) -> Result<(), PlException> {
        for frame in self.frames.iter_mut().rev() {
            if let Some(variable) = frame.get_mut(&name.to_uppercase()) {
                if variable.is_constant {
                    return Err(PlException::new("VALUE_ERROR", format!("cannot assign to CONSTANT {}", name)));
                }
                variable.value = value;
                return Ok(());
            }
        }
        // Lenient: an undeclared target becomes a variable in the
        // current frame instead of failing the whole block.
        let frame = self.frames.last_mut().expect("scope frame missing");
        frame.insert(name.to_uppercase(), PlVariable { value, is_constant: false });
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Cursor state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct CursorState {
    query: Statement,
    rows: Vec<Vec<Value>>,
    next_index: usize,
    is_open: bool,
    found: Option<bool>,
    rowcount: i64,
}

impl CursorState {
    fn new(query: Statement) -> Self {
        CursorState { query, rows: Vec::new(), next_index: 0, is_open: false, found: None, rowcount: 0 }
    }
}

// ---------------------------------------------------------------------------
// Executor
// ---------------------------------------------------------------------------

pub struct PlExecutor<'store> {
    store: &'store mut Store,
    output: Vec<String>,
    last_rowcount: i64,
    last_found: Option<bool>,
    cursors: HashMap<String, CursorState>,
    call_depth: usize,
}

impl<'store> PlExecutor<'store> {
    fn new(store: &'store mut Store) -> Self {
        PlExecutor { store, output: Vec::new(), last_rowcount: 0, last_found: None, cursors: HashMap::new(), call_depth: 0 }
    }

    fn result_string(&self) -> String {
        if self.output.is_empty() {
            "PL/SQL procedure successfully completed.".to_string()
        } else {
            self.output.join("\n")
        }
    }

    fn exec_block(&mut self, block: &PlBlock, env: &mut PlEnv) -> Result<PlFlow, PlException> {
        env.push_frame();
        let declaration_result = self.declare_block_variables(block, env);
        let result = match declaration_result {
            Err(exception) => Err(exception),
            Ok(()) => self.exec_statements(&block.body, env),
        };
        let handled = match result {
            Err(exception) => match block.handlers.iter().find(|handler| exception.matches_handler(handler)) {
                Some(handler) => {
                    let handler_body = handler.body.clone();
                    self.exec_statements(&handler_body, env)
                }
                None => Err(exception),
            },
            Ok(flow) => Ok(flow),
        };
        env.pop_frame();
        handled
    }

    fn declare_block_variables(&mut self, block: &PlBlock, env: &mut PlEnv) -> Result<(), PlException> {
        for declaration in &block.declarations {
            match declaration.kind {
                PlDeclKind::Exception => {}
                PlDeclKind::Cursor => {
                    if let Some(query) = &declaration.cursor_query {
                        self.cursors.insert(declaration.name.to_uppercase(), CursorState::new((**query).clone()));
                    }
                }
                PlDeclKind::Variable => {
                    let value = match &declaration.default {
                        Some(default_expr) => self.eval_pl(default_expr, env)?,
                        None => Value::Null,
                    };
                    env.declare(&declaration.name, value, declaration.is_constant);
                }
            }
        }
        Ok(())
    }

    fn exec_statements(&mut self, statements: &[PlStmt], env: &mut PlEnv) -> Result<PlFlow, PlException> {
        for statement in statements {
            match self.exec_statement(statement, env)? {
                PlFlow::Normal => {}
                flow => return Ok(flow),
            }
        }
        Ok(PlFlow::Normal)
    }

    fn exec_statement(&mut self, statement: &PlStmt, env: &mut PlEnv) -> Result<PlFlow, PlException> {
        match statement {
            PlStmt::Assign { target, value } => {
                let evaluated = self.eval_pl(value, env)?;
                env.assign(target, evaluated)?;
                Ok(PlFlow::Normal)
            }
            PlStmt::Sql(sql_statement) => {
                self.exec_sql_statement(sql_statement, env)?;
                Ok(PlFlow::Normal)
            }
            PlStmt::SelectInto { query, targets } => {
                self.exec_select_into(query, targets, env)?;
                Ok(PlFlow::Normal)
            }
            PlStmt::If { branches, else_body } => {
                for (condition, body) in branches {
                    if truthy(self.eval_pl(condition, env)?) {
                        return self.exec_statements(body, env);
                    }
                }
                match else_body {
                    Some(body) => self.exec_statements(body, env),
                    None => Ok(PlFlow::Normal),
                }
            }
            PlStmt::Case { selector, branches, else_body } => {
                match selector {
                    None => {
                        for (condition, body) in branches {
                            if truthy(self.eval_pl(condition, env)?) {
                                return self.exec_statements(body, env);
                            }
                        }
                    }
                    Some(selector_expression) => {
                        let selector_value = self.eval_pl(selector_expression, env)?;
                        for (when_expression, body) in branches {
                            let when_value = self.eval_pl(when_expression, env)?;
                            if !selector_value.is_null()
                                && !when_value.is_null()
                                && cmp_val(&selector_value, &when_value) == std::cmp::Ordering::Equal
                            {
                                return self.exec_statements(body, env);
                            }
                        }
                    }
                }
                match else_body {
                    Some(body) => self.exec_statements(body, env),
                    None => Ok(PlFlow::Normal),
                }
            }
            PlStmt::Loop { body } => {
                let mut iterations = 0i64;
                loop {
                    iterations += 1;
                    if iterations > MAX_LOOP_ITERATIONS {
                        return Err(PlException::new("VALUE_ERROR", "loop iteration limit exceeded"));
                    }
                    match self.exec_statements(body, env)? {
                        PlFlow::ExitLoop => return Ok(PlFlow::Normal),
                        PlFlow::Return(value) => return Ok(PlFlow::Return(value)),
                        PlFlow::Normal => {}
                    }
                }
            }
            PlStmt::While { condition, body } => {
                let mut iterations = 0i64;
                while truthy(self.eval_pl(condition, env)?) {
                    iterations += 1;
                    if iterations > MAX_LOOP_ITERATIONS {
                        return Err(PlException::new("VALUE_ERROR", "loop iteration limit exceeded"));
                    }
                    match self.exec_statements(body, env)? {
                        PlFlow::ExitLoop => return Ok(PlFlow::Normal),
                        PlFlow::Return(value) => return Ok(PlFlow::Return(value)),
                        PlFlow::Normal => {}
                    }
                }
                Ok(PlFlow::Normal)
            }
            PlStmt::For { variable, low, high, reverse, body } => {
                let low_value = self.eval_pl(low, env)?;
                let high_value = self.eval_pl(high, env)?;
                let low_number = numeric_value(&low_value).ok_or_else(|| PlException::new("VALUE_ERROR", "FOR loop bound is not numeric"))?;
                let high_number = numeric_value(&high_value).ok_or_else(|| PlException::new("VALUE_ERROR", "FOR loop bound is not numeric"))?;
                env.push_frame();
                let mut iteration = if *reverse { high_number } else { low_number };
                let mut flow = PlFlow::Normal;
                loop {
                    if *reverse && iteration < low_number { break; }
                    if !*reverse && iteration > high_number { break; }
                    env.declare(variable, Value::Int(iteration), false);
                    match self.exec_statements(body, env) {
                        Ok(PlFlow::ExitLoop) => break,
                        Ok(PlFlow::Return(value)) => { flow = PlFlow::Return(value); break; }
                        Ok(PlFlow::Normal) => {}
                        Err(exception) => {
                            env.pop_frame();
                            return Err(exception);
                        }
                    }
                    if *reverse { iteration -= 1; } else { iteration += 1; }
                }
                env.pop_frame();
                Ok(flow)
            }
            PlStmt::Exit { condition } => {
                let should_exit = match condition {
                    None => true,
                    Some(condition) => truthy(self.eval_pl(condition, env)?),
                };
                if should_exit { Ok(PlFlow::ExitLoop) } else { Ok(PlFlow::Normal) }
            }
            PlStmt::Null => Ok(PlFlow::Normal),
            PlStmt::Return(value) => {
                let evaluated = match value {
                    Some(expr) => Some(self.eval_pl(expr, env)?),
                    None => None,
                };
                Ok(PlFlow::Return(evaluated))
            }
            PlStmt::Raise(name) => Err(PlException::new(name.as_deref().unwrap_or("RAISED_EXCEPTION"), "")),
            PlStmt::PutLine(expr) => {
                let value = self.eval_pl(expr, env)?;
                self.output.push(if value.is_null() { String::new() } else { value.to_text() });
                Ok(PlFlow::Normal)
            }
            PlStmt::Call { name, args } => {
                self.call_routine(name, args, env)?;
                Ok(PlFlow::Normal)
            }
            PlStmt::Block(block) => self.exec_block(block, env),
            PlStmt::OpenCursor(name) => {
                self.open_cursor(name, env)?;
                Ok(PlFlow::Normal)
            }
            PlStmt::FetchCursor { cursor, targets } => {
                self.fetch_cursor(cursor, targets, env)?;
                Ok(PlFlow::Normal)
            }
            PlStmt::CloseCursor(name) => {
                self.close_cursor(name)?;
                Ok(PlFlow::Normal)
            }
        }
    }

    fn exec_sql_statement(&mut self, statement: &Statement, env: &mut PlEnv) -> Result<(), PlException> {
        let substituted = substitute_vars_in_statement(statement, env);
        let is_select = matches!(substituted, Statement::Select { .. } | Statement::Compound { .. });
        let result_text = crate::sql::exec_stmt(&substituted, self.store);
        if result_text.starts_with("ORA-") {
            return Err(PlException::from_ora_message(&result_text));
        }
        if is_select {
            self.output.push(result_text);
        } else if let Some(rowcount) = parse_rowcount(&result_text) {
            self.last_rowcount = rowcount;
            self.last_found = Some(rowcount > 0);
        }
        Ok(())
    }

    fn exec_select_into(&mut self, query: &Statement, targets: &[String], env: &mut PlEnv) -> Result<(), PlException> {
        let substituted = substitute_vars_in_statement(query, env);
        let (_cols, rows) = crate::mlir::select_rows(self.store, &substituted)
            .map_err(|message| PlException::from_ora_message(&message))?;
        if rows.is_empty() {
            return Err(PlException::new("NO_DATA_FOUND", ""));
        }
        if rows.len() > 1 {
            return Err(PlException::new("TOO_MANY_ROWS", ""));
        }
        let row = &rows[0];
        if row.len() != targets.len() {
            return Err(PlException::new("VALUE_ERROR", "SELECT INTO target count does not match query columns"));
        }
        for (target, value) in targets.iter().zip(row.iter()) {
            env.assign(target, value.clone())?;
        }
        self.last_rowcount = 1;
        self.last_found = Some(true);
        Ok(())
    }

    fn open_cursor(&mut self, name: &str, env: &mut PlEnv) -> Result<(), PlException> {
        let query = self.cursors.get(&name.to_uppercase())
            .ok_or_else(|| PlException::new("INVALID_CURSOR", format!("unknown cursor {}", name)))?
            .query.clone();
        if self.cursors.get(&name.to_uppercase()).map(|state| state.is_open).unwrap_or(false) {
            return Err(PlException::new("CURSOR_ALREADY_OPEN", name));
        }
        let substituted = substitute_vars_in_statement(&query, env);
        let (_cols, rows) = crate::mlir::select_rows(self.store, &substituted)
            .map_err(|message| PlException::from_ora_message(&message))?;
        if let Some(state) = self.cursors.get_mut(&name.to_uppercase()) {
            state.rows = rows;
            state.next_index = 0;
            state.is_open = true;
            state.found = None;
            state.rowcount = 0;
        }
        Ok(())
    }

    fn fetch_cursor(&mut self, name: &str, targets: &[String], env: &mut PlEnv) -> Result<(), PlException> {
        let cursor = self.cursors.get_mut(&name.to_uppercase())
            .ok_or_else(|| PlException::new("INVALID_CURSOR", format!("unknown cursor {}", name)))?;
        if !cursor.is_open {
            return Err(PlException::new("INVALID_CURSOR", name));
        }
        if cursor.next_index >= cursor.rows.len() {
            cursor.found = Some(false);
            return Ok(());
        }
        let row = cursor.rows[cursor.next_index].clone();
        if row.len() != targets.len() {
            return Err(PlException::new("VALUE_ERROR", "FETCH target count does not match cursor columns"));
        }
        cursor.next_index += 1;
        cursor.found = Some(true);
        cursor.rowcount += 1;
        for (target, value) in targets.iter().zip(row.iter()) {
            env.assign(target, value.clone())?;
        }
        Ok(())
    }

    fn close_cursor(&mut self, name: &str) -> Result<(), PlException> {
        let cursor = self.cursors.get_mut(&name.to_uppercase())
            .ok_or_else(|| PlException::new("INVALID_CURSOR", format!("unknown cursor {}", name)))?;
        if !cursor.is_open {
            return Err(PlException::new("INVALID_CURSOR", name));
        }
        cursor.is_open = false;
        Ok(())
    }

    fn call_routine(&mut self, name: &str, args: &[Expr], caller_env: &mut PlEnv) -> Result<Option<Value>, PlException> {
        if self.call_depth >= MAX_CALL_DEPTH {
            return Err(PlException::new("VALUE_ERROR", "routine call depth exceeded"));
        }
        let routine = self.store.db.routines.iter()
            .find(|candidate| candidate.name.eq_ignore_ascii_case(name))
            .cloned()
            .ok_or_else(|| PlException::new("PROCEDURE_DOES_NOT_EXIST", name))?;
        let mut routine_env = PlEnv::new();
        routine_env.push_frame();
        let mut writebacks: Vec<(String, String)> = Vec::new();
        for (position, param) in routine.params.iter().enumerate() {
            let caller_variable = match args.get(position) {
                Some(Expr::Col(column)) if !column.contains('.') && caller_env.has_variable(column) => Some(column.clone()),
                _ => None,
            };
            let initial_value = match param.mode {
                PlParamMode::Out => Value::Null,
                _ => match args.get(position) {
                    Some(arg_expr) => self.eval_pl(arg_expr, caller_env)?,
                    None => match &param.default {
                        Some(default) => self.eval_pl(default, &mut routine_env)?,
                        None => Value::Null,
                    },
                },
            };
            if matches!(param.mode, PlParamMode::Out | PlParamMode::InOut) {
                if let Some(caller_name) = caller_variable { writebacks.push((caller_name, param.name.clone())); }
            }
            routine_env.declare(&param.name, initial_value, false);
        }
        self.call_depth += 1;
        let flow = self.exec_block(&routine.block, &mut routine_env);
        self.call_depth -= 1;
        let return_value = match flow? {
            PlFlow::Return(value) => value,
            _ => None,
        };
        for (caller_name, param_name) in writebacks {
            if let Some(updated) = routine_env.lookup(&param_name) {
                caller_env.assign(&caller_name, updated)?;
            }
        }
        Ok(return_value)
    }

    // ---- expression evaluation with variables and user functions ----

    fn eval_pl(&mut self, expr: &Expr, env: &mut PlEnv) -> Result<Value, PlException> {
        match expr {
            Expr::Prior(_) => Ok(Value::Null),
            Expr::Lit(value) => Ok(value.clone()),
            Expr::Col(name) => {
                if name.contains('.') { Ok(Value::Null) } else { Ok(env.lookup(name).unwrap_or(Value::Null)) }
            }
            Expr::Un { op, inner } => Ok(eval_un(op, self.eval_pl(inner, env)?)),
            Expr::Bin { op, left, right } => {
                let left_value = self.eval_pl(left, env)?;
                let right_value = self.eval_pl(right, env)?;
                if op == "/" && is_zero(&right_value) {
                    return Err(PlException::new("ZERO_DIVIDE", ""));
                }
                Ok(eval_bin(op, left_value, right_value))
            }
            Expr::Call { name, args, .. } => self.eval_call_pl(name, args, env),
            Expr::In { expr, list, negated } => {
                let value = self.eval_pl(expr, env)?;
                if value.is_null() { return Ok(Value::Null); }
                let mut saw_null = false;
                for item in list {
                    let item_value = self.eval_pl(item, env)?;
                    if item_value.is_null() { saw_null = true; continue; }
                    if cmp_val(&value, &item_value) == std::cmp::Ordering::Equal { return Ok(Value::Bool(!negated)); }
                }
                Ok(if saw_null { Value::Null } else { Value::Bool(*negated) })
            }
            Expr::Like { expr, pattern, escape, negated } => {
                let value = self.eval_pl(expr, env)?;
                let pattern_value = self.eval_pl(pattern, env)?;
                if value.is_null() || pattern_value.is_null() { return Ok(Value::Null); }
                let escape_char = match escape {
                    Some(escape_expr) => self.eval_pl(escape_expr, env).ok()
                        .and_then(|v| match v { Value::Text(text) => text.chars().next(), _ => None }),
                    None => None,
                };
                let matched = like_match(&pattern_value.to_text(), &value.to_text(), escape_char);
                Ok(Value::Bool(if *negated { !matched } else { matched }))
            }
            Expr::Between { expr, lo, hi, negated } => {
                let value = self.eval_pl(expr, env)?;
                let low = self.eval_pl(lo, env)?;
                let high = self.eval_pl(hi, env)?;
                if value.is_null() || low.is_null() || high.is_null() { return Ok(Value::Null); }
                let inside = cmp_val(&value, &low) != std::cmp::Ordering::Less
                    && cmp_val(&value, &high) != std::cmp::Ordering::Greater;
                Ok(Value::Bool(if *negated { !inside } else { inside }))
            }
            Expr::IsNull { expr, negated } => {
                let value = self.eval_pl(expr, env)?;
                Ok(Value::Bool(value.is_null() != *negated))
            }
            Expr::DistinctFrom { left, right, negated } => {
                let left_value = self.eval_pl(left, env)?;
                let right_value = self.eval_pl(right, env)?;
                let distinct = match (&left_value, &right_value) {
                    (Value::Null, Value::Null) => false,
                    (Value::Null, _) | (_, Value::Null) => true,
                    _ => cmp_val(&left_value, &right_value) != std::cmp::Ordering::Equal,
                };
                Ok(Value::Bool(distinct != *negated))
            }
            Expr::Case { base, whens, else_ } => {
                let base_value = match base { Some(base_expr) => Some(self.eval_pl(base_expr, env)?), None => None };
                for (when_expr, result_expr) in whens {
                    let hit = match &base_value {
                        Some(base) => {
                            let when_value = self.eval_pl(when_expr, env)?;
                            !base.is_null() && !when_value.is_null()
                                && cmp_val(base, &when_value) == std::cmp::Ordering::Equal
                        }
                        None => truthy(self.eval_pl(when_expr, env)?),
                    };
                    if hit { return self.eval_pl(result_expr, env); }
                }
                match else_ {
                    Some(else_expr) => self.eval_pl(else_expr, env),
                    None => Ok(Value::Null),
                }
            }
            Expr::Cast { expr, ty } => Ok(cast_value(&self.eval_pl(expr, env)?, ty)),
            Expr::Bind(_) => Ok(Value::Null),
            Expr::Subquery(query) => {
                let substituted = substitute_vars_in_statement(query, env);
                let (_cols, rows) = crate::mlir::select_rows(self.store, &substituted)
                    .map_err(|message| PlException::from_ora_message(&message))?;
                if rows.is_empty() { Ok(Value::Null) }
                else if rows.len() > 1 { Err(PlException::new("TOO_MANY_ROWS", "")) }
                else { Ok(rows[0].first().cloned().unwrap_or(Value::Null)) }
            }
            Expr::InSubquery { expr, subquery, negated } => {
                let value = self.eval_pl(expr, env)?;
                if value.is_null() { return Ok(Value::Null); }
                let substituted = substitute_vars_in_statement(subquery, env);
                let (_cols, rows) = crate::mlir::select_rows(self.store, &substituted)
                    .map_err(|message| PlException::from_ora_message(&message))?;
                let mut saw_null = false;
                for row in &rows {
                    let candidate = row.first().cloned().unwrap_or(Value::Null);
                    if candidate.is_null() { saw_null = true; continue; }
                    if cmp_val(&value, &candidate) == std::cmp::Ordering::Equal { return Ok(Value::Bool(!negated)); }
                }
                Ok(if saw_null { Value::Null } else { Value::Bool(*negated) })
            }
            Expr::Exists(subquery) => {
                let substituted = substitute_vars_in_statement(subquery, env);
                let (_cols, rows) = crate::mlir::select_rows(self.store, &substituted)
                    .map_err(|message| PlException::from_ora_message(&message))?;
                Ok(Value::Bool(!rows.is_empty()))
            }
            Expr::Quantified { op, left, subquery, all } => {
                let left_value = self.eval_pl(left, env)?;
                let substituted = substitute_vars_in_statement(subquery, env);
                let (_cols, rows) = crate::mlir::select_rows(self.store, &substituted)
                    .map_err(|message| PlException::from_ora_message(&message))?;
                let mut saw_unknown = false;
                for row in &rows {
                    let candidate = row.first().cloned().unwrap_or(Value::Null);
                    match eval_bin(op, left_value.clone(), candidate) {
                        Value::Bool(true) if !all => return Ok(Value::Bool(true)),
                        Value::Bool(false) if *all => return Ok(Value::Bool(false)),
                        Value::Null => saw_unknown = true,
                        _ => {}
                    }
                }
                Ok(if saw_unknown { Value::Null } else { Value::Bool(*all) })
            }
            Expr::QuantifiedValues { op, left, values, all } => {
                let left_value = self.eval_pl(left, env)?;
                let mut saw_unknown = false;
                for candidate in values {
                    match eval_bin(op, left_value.clone(), candidate.clone()) {
                        Value::Bool(true) if !*all => return Ok(Value::Bool(true)),
                        Value::Bool(false) if *all => return Ok(Value::Bool(false)),
                        Value::Null => saw_unknown = true,
                        _ => {}
                    }
                }
                Ok(if saw_unknown { Value::Null } else { Value::Bool(*all) })
            }
            Expr::Window { .. } => Ok(Value::Null),
        }
    }

    fn eval_call_pl(&mut self, name: &str, args: &[Expr], env: &mut PlEnv) -> Result<Value, PlException> {
        if name == "PL_ATTRIBUTE" {
            return Ok(self.eval_attribute(args));
        }
        if self.store.db.routines.iter().any(|routine| routine.is_function && routine.name.eq_ignore_ascii_case(name)) {
            let literal_args: Vec<Expr> = args.iter()
                .map(|arg| self.eval_pl(arg, env).map(Expr::Lit))
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(self.call_routine(name, &literal_args, env)?.unwrap_or(Value::Null));
        }
        if name == "NEXTVAL" || name == "CURRVAL" {
            // Sequence calls take a column-like name, not a variable value.
            let empty_cols: Vec<super::ast::Column> = Vec::new();
            let empty_values: Vec<Value> = Vec::new();
            let empty_tables: Vec<String> = Vec::new();
            let row = RowCtx::new(&empty_cols, &empty_values, &empty_tables);
            return Ok(eval_call(name, args, &row));
        }
        let literal_args: Vec<Expr> = args.iter()
            .map(|arg| self.eval_pl(arg, env).map(Expr::Lit))
            .collect::<Result<Vec<_>, _>>()?;
        let empty_cols: Vec<super::ast::Column> = Vec::new();
        let empty_values: Vec<Value> = Vec::new();
        let empty_tables: Vec<String> = Vec::new();
        let row = RowCtx::new(&empty_cols, &empty_values, &empty_tables);
        Ok(eval_call(name, &literal_args, &row))
    }

    fn eval_attribute(&self, args: &[Expr]) -> Value {
        let (owner, attribute) = match (args.get(0), args.get(1)) {
            (Some(Expr::Col(owner)), Some(Expr::Lit(Value::Text(attribute)))) => (owner.clone(), attribute.to_uppercase()),
            _ => return Value::Null,
        };
        if owner == "SQL" {
            return match attribute.as_str() {
                "ROWCOUNT" => Value::Int(self.last_rowcount),
                "FOUND" => self.last_found.map(Value::Bool).unwrap_or(Value::Null),
                "NOTFOUND" => self.last_found.map(|found| Value::Bool(!found)).unwrap_or(Value::Null),
                _ => Value::Null,
            };
        }
        match self.cursors.get(&owner.to_uppercase()) {
            None => Value::Null,
            Some(cursor) => match attribute.as_str() {
                "ISOPEN" => Value::Bool(cursor.is_open),
                "FOUND" => cursor.found.map(Value::Bool).unwrap_or(Value::Null),
                "NOTFOUND" => cursor.found.map(|found| Value::Bool(!found)).unwrap_or(Value::Null),
                "ROWCOUNT" => Value::Int(cursor.rowcount),
                _ => Value::Null,
            },
        }
    }
}

pub fn execute_pl_block(block: &PlBlock, store: &mut Store) -> String {
    // Numeric-only blocks run as generated machine code; anything else
    // (and any runtime abort) falls through to the interpreter.
    if let Some(result) = crate::plsql_codegen::try_execute_compiled(block) {
        return result;
    }
    let mut executor = PlExecutor::new(store);
    let mut env = PlEnv::new();
    match executor.exec_block(block, &mut env) {
        Ok(_) => executor.result_string(),
        Err(exception) => exception.to_ora_string(),
    }
}

pub fn execute_call(name: &str, args: &[Expr], store: &mut Store) -> String {
    let mut executor = PlExecutor::new(store);
    let mut env = PlEnv::new();
    env.push_frame();
    match executor.call_routine(name, args, &mut env) {
        Ok(_) => executor.result_string(),
        Err(exception) => exception.to_ora_string(),
    }
}

fn numeric_value(value: &Value) -> Option<i64> {
    match value {
        Value::Int(number) => Some(*number),
        Value::Float(number) => Some(*number as i64),
        Value::Text(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn is_zero(value: &Value) -> bool {
    match value {
        Value::Int(number) => *number == 0,
        Value::Float(number) => *number == 0.0,
        _ => false,
    }
}

fn parse_rowcount(result_text: &str) -> Option<i64> {
    let mut parts = result_text.split_whitespace();
    let count: i64 = parts.next()?.parse().ok()?;
    let next = parts.next()?;
    if next.starts_with("row") { Some(count) } else { None }
}

// ---------------------------------------------------------------------------
// Variable substitution for embedded SQL
// ---------------------------------------------------------------------------

fn substitute_vars_in_expr(expr: &Expr, env: &PlEnv) -> Expr {
    match expr {
        Expr::Col(name) => {
            if !name.contains('.') {
                if let Some(value) = env.lookup(name) { return Expr::Lit(value); }
            }
            expr.clone()
        }
        Expr::Bin { op, left, right } => Expr::Bin {
            op: op.clone(),
            left: Box::new(substitute_vars_in_expr(left, env)),
            right: Box::new(substitute_vars_in_expr(right, env)),
        },
        Expr::Un { op, inner } => Expr::Un { op: op.clone(), inner: Box::new(substitute_vars_in_expr(inner, env)) },
        Expr::Call { name, args, distinct } => Expr::Call {
            name: name.clone(),
            args: args.iter().map(|arg| substitute_vars_in_expr(arg, env)).collect(),
            distinct: *distinct,
        },
        Expr::In { expr, list, negated } => Expr::In {
            expr: Box::new(substitute_vars_in_expr(expr, env)),
            list: list.iter().map(|item| substitute_vars_in_expr(item, env)).collect(),
            negated: *negated,
        },
        Expr::Like { expr, pattern, escape, negated } => Expr::Like {
            expr: Box::new(substitute_vars_in_expr(expr, env)),
            pattern: Box::new(substitute_vars_in_expr(pattern, env)),
            escape: escape.as_ref().map(|escape_expr| Box::new(substitute_vars_in_expr(escape_expr, env))),
            negated: *negated,
        },
        Expr::Between { expr, lo, hi, negated } => Expr::Between {
            expr: Box::new(substitute_vars_in_expr(expr, env)),
            lo: Box::new(substitute_vars_in_expr(lo, env)),
            hi: Box::new(substitute_vars_in_expr(hi, env)),
            negated: *negated,
        },
        Expr::IsNull { expr, negated } => Expr::IsNull {
            expr: Box::new(substitute_vars_in_expr(expr, env)),
            negated: *negated,
        },
        Expr::DistinctFrom { left, right, negated } => Expr::DistinctFrom {
            left: Box::new(substitute_vars_in_expr(left, env)),
            right: Box::new(substitute_vars_in_expr(right, env)),
            negated: *negated,
        },
        Expr::Case { base, whens, else_ } => Expr::Case {
            base: base.as_ref().map(|base_expr| Box::new(substitute_vars_in_expr(base_expr, env))),
            whens: whens.iter().map(|(when_expr, result_expr)| (
                substitute_vars_in_expr(when_expr, env),
                substitute_vars_in_expr(result_expr, env),
            )).collect(),
            else_: else_.as_ref().map(|else_expr| Box::new(substitute_vars_in_expr(else_expr, env))),
        },
        Expr::Cast { expr, ty } => Expr::Cast {
            expr: Box::new(substitute_vars_in_expr(expr, env)),
            ty: ty.clone(),
        },
        Expr::Subquery(query) => Expr::Subquery(Box::new(substitute_vars_in_statement(query, env))),
        Expr::InSubquery { expr, subquery, negated } => Expr::InSubquery {
            expr: Box::new(substitute_vars_in_expr(expr, env)),
            subquery: Box::new(substitute_vars_in_statement(subquery, env)),
            negated: *negated,
        },
        Expr::Exists(subquery) => Expr::Exists(Box::new(substitute_vars_in_statement(subquery, env))),
        Expr::Quantified { op, left, subquery, all } => Expr::Quantified {
            op: op.clone(),
            left: Box::new(substitute_vars_in_expr(left, env)),
            subquery: Box::new(substitute_vars_in_statement(subquery, env)),
            all: *all,
        },
        Expr::Window { func, args, partition_by, order_by } => Expr::Window {
            func: func.clone(),
            args: args.iter().map(|arg| substitute_vars_in_expr(arg, env)).collect(),
            partition_by: partition_by.iter().map(|arg| substitute_vars_in_expr(arg, env)).collect(),
            order_by: order_by.iter().map(|(key, asc)| (substitute_vars_in_expr(key, env), *asc)).collect(),
        },
        _ => expr.clone(),
    }
}

fn substitute_vars_in_statement(statement: &Statement, env: &PlEnv) -> Statement {
    match statement {
        Statement::Select { tables, joins, cols, select_exprs, where_expr, group_by, having, order, limit, distinct, for_update, derived, offset, fetch_with_ties, grouping_sets, fetch_percent, sample, connect_by, connect_start, connect_nocycle, pivot, model_rules } => {
            Statement::Select {
                tables: tables.clone(),
                joins: joins.iter().map(|join| {
                    let mut updated = join.clone();
                    if let Some(on_expr) = &join.on_expr { updated.on_expr = Some(substitute_vars_in_expr(on_expr, env)); }
                    updated
                }).collect(),
                cols: cols.clone(),
                select_exprs: select_exprs.iter().map(|expr| substitute_vars_in_expr(expr, env)).collect(),
                where_expr: where_expr.as_ref().map(|expr| substitute_vars_in_expr(expr, env)),
                group_by: group_by.iter().map(|expr| substitute_vars_in_expr(expr, env)).collect(),
                having: having.as_ref().map(|expr| substitute_vars_in_expr(expr, env)),
                order: order.clone(),
                limit: *limit,
                distinct: *distinct,
                for_update: *for_update,
                derived: derived.iter().map(|(name, query)| (name.clone(), Box::new(substitute_vars_in_statement(query, env)))).collect(),
                offset: *offset,
                fetch_with_ties: *fetch_with_ties,
                grouping_sets: grouping_sets.iter().map(|set| set.iter().map(|expr| substitute_vars_in_expr(expr, env)).collect()).collect(),
                fetch_percent: *fetch_percent,
                sample: *sample,
                connect_by: connect_by.as_ref().map(|e| substitute_vars_in_expr(e, env)),
                connect_start: connect_start.as_ref().map(|e| substitute_vars_in_expr(e, env)),
                connect_nocycle: *connect_nocycle,
                pivot: pivot.clone(),
                model_rules: model_rules.clone(),
            }
        }
        Statement::Compound { op, all, left, right, order, limit } => Statement::Compound {
            op: op.clone(),
            all: *all,
            left: Box::new(substitute_vars_in_statement(left, env)),
            right: Box::new(substitute_vars_in_statement(right, env)),
            order: order.clone(),
            limit: *limit,
        },
        Statement::Insert(table, cols, rows) => Statement::Insert(
            table.clone(),
            cols.clone(),
            rows.iter().map(|row| row.iter().map(|expr| substitute_vars_in_expr(expr, env)).collect()).collect(),
        ),
        Statement::InsertReturning(table, cols, rows, returning) => Statement::InsertReturning(
            table.clone(),
            cols.clone(),
            rows.iter().map(|row| row.iter().map(|expr| substitute_vars_in_expr(expr, env)).collect()).collect(),
            returning.iter().map(|expr| substitute_vars_in_expr(expr, env)).collect(),
        ),
        Statement::InsertSelect(table, cols, query) => Statement::InsertSelect(
            table.clone(),
            cols.clone(),
            Box::new(substitute_vars_in_statement(query, env)),
        ),
        Statement::Update(table, assigns, condition) => Statement::Update(
            table.clone(),
            assigns.iter().map(|(column, expr)| (column.clone(), substitute_vars_in_expr(expr, env))).collect(),
            condition.as_ref().map(|expr| substitute_vars_in_expr(expr, env)),
        ),
        Statement::Delete(table, condition) => Statement::Delete(
            table.clone(),
            condition.as_ref().map(|expr| substitute_vars_in_expr(expr, env)),
        ),
        Statement::Merge { target, target_alias, source, source_alias, on, matched, matched_delete, not_matched } => {
            Statement::Merge {
                target: target.clone(),
                target_alias: target_alias.clone(),
                source: match source {
                    super::ast::MergeSource::Table(name) => super::ast::MergeSource::Table(name.clone()),
                    super::ast::MergeSource::Query(query) => super::ast::MergeSource::Query(Box::new(substitute_vars_in_statement(query, env))),
                },
                source_alias: source_alias.clone(),
                on: substitute_vars_in_expr(on, env),
                matched: matched.as_ref().map(|assigns| assigns.iter()
                    .map(|(column, expr)| (column.clone(), substitute_vars_in_expr(expr, env))).collect()),
                matched_delete: matched_delete.as_ref().map(|expr| substitute_vars_in_expr(expr, env)),
                not_matched: not_matched.as_ref().map(|(cols, values)| (
                    cols.clone(),
                    values.iter().map(|expr| substitute_vars_in_expr(expr, env)).collect(),
                )),
            }
        }
        Statement::Values(rows) => Statement::Values(
            rows.iter().map(|row| row.iter().map(|expr| substitute_vars_in_expr(expr, env)).collect()).collect(),
        ),
        Statement::CreateTableAs(name, query) => Statement::CreateTableAs(name.clone(), Box::new(substitute_vars_in_statement(query, env))),
        Statement::CreateView(name, query) => Statement::CreateView(name.clone(), Box::new(substitute_vars_in_statement(query, env))),
        _ => statement.clone(),
    }
}
