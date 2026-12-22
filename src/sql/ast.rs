// ast.rs — data model shared by parser and executor.
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum ColTy { Int, Float, Text }

#[derive(Debug, Clone)]
pub struct Column { pub name: String, pub ty: ColTy, pub len: usize }

#[derive(Debug, Clone)]
pub struct Table { pub name: String, pub cols: Vec<Column>, pub rows: Vec<Vec<Value>> }

#[derive(Debug, Clone)]
pub enum Value { Null, Int(i64), Float(f64), Text(String), Bool(bool) }

impl Value {
    pub fn ty(&self) -> ColTy {
        match self { Value::Int(_) => ColTy::Int, Value::Float(_) => ColTy::Float, _ => ColTy::Text }
    }
    pub fn to_text(&self) -> String {
        match self {
            Value::Null => "NULL".to_string(),
            Value::Int(n) => n.to_string(),
            Value::Float(f) => format!("{:.15}", f),
            Value::Text(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
        }
    }
    pub fn is_null(&self) -> bool { matches!(self, Value::Null) }
}

#[derive(Debug, Clone)]
pub enum Expr {
    Lit(Value),
    Col(String),
    Bin { op: String, left: Box<Expr>, right: Box<Expr> },
    Un { op: String, inner: Box<Expr> },
    Call { name: String, args: Vec<Expr> },
}

impl fmt::Display for Value { fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result { write!(f, "{}", self.to_text()) } }
impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Expr::Lit(v) => write!(f, "{}", v.to_text()),
            Expr::Col(c) => write!(f, "\"{}\"", c),
            Expr::Bin { op, left, right } => write!(f, "({} {} {})", left, op, right),
            Expr::Un { op, inner } => write!(f, "({} {})", op, inner),
            Expr::Call { name, args } => write!(f, "{}({})", name, args.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(", ")),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Statement {
    CreateDatabase(String),
    DropDatabase(String),
    CreateTable(String, Vec<Column>),
    DropTable(String),
    CreateIndex(String, String, String),
    AddColumn(String, String, ColTy),
    Insert(String, Vec<String>, Vec<Vec<Expr>>),
    Select { tables: Vec<String>, join_on: Option<(String, String, String)>, cols: Vec<String>, select_exprs: Vec<Expr>, where_expr: Option<Expr>, order: Option<(String, bool)>, limit: Option<i64> },
    Update(String, Vec<(String, Expr)>, Option<Expr>),
    Delete(String, Option<Expr>),
    Commit,
    Rollback,
    Describe(String),
    Show(Option<String>, Option<String>),
    Empty,
}
