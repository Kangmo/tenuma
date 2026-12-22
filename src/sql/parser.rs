// parser.rs — recursive-descent SQL parser for the supported surface.
use super::lexer::Tok;
use super::ast::{Statement, Expr, Value, Column, ColTy};

pub struct Parser {
    toks: Vec<Tok>,
    i: usize,
}

impl Parser {
    pub fn new(toks: Vec<Tok>) -> Self { Parser { toks, i: 0 } }
    fn peek(&self) -> &Tok { &self.toks[self.i] }
    fn next(&mut self) -> Tok { let t = self.toks[self.i].clone(); self.i += 1; t }
    fn at_op(&self, op: &str) -> bool { matches!(self.peek(), Tok::Op(o) if o == op) }
    fn eat_op(&mut self, op: &str) -> bool {
        if self.at_op(op) { self.next(); true } else { false }
    }
    fn is_kw(&self, k: &str) -> bool { matches!(&self.peek(), Tok::Ident(s) if s == k) }
    fn eat_kw(&mut self, k: &str) -> bool { if self.is_kw(k) { self.next(); true } else { false } }

    pub fn parse(mut self) -> Statement {
        let kw = match self.peek() {
            Tok::Ident(s) => s.clone(),
            _ => return Statement::Empty,
        };
        match kw.as_str() {
            "CREATE" => { let _ = self.next(); if self.eat_kw("DATABASE") { let name = self.ident(); return Statement::CreateDatabase(name); } if self.eat_kw("TABLE") { return self.parse_create_table(); } if self.eat_kw("INDEX") { return self.parse_create_index(); } Statement::Empty }
            "DROP" => { let _ = self.next(); if self.eat_kw("DATABASE") { let name = self.ident(); return Statement::DropDatabase(name); } if self.eat_kw("TABLE") { let name = self.ident(); return Statement::DropTable(name); } Statement::Empty }
            "ALTER" => { let _ = self.next(); if self.eat_kw("TABLE") { let t = self.ident(); self.eat_kw("ADD"); self.eat_kw("COLUMN"); let c = self.ident(); let ty = self.column_type(); return Statement::AddColumn(t, c, ty); } Statement::Empty }
            "INSERT" => { let _ = self.next(); self.eat_kw("INTO"); let table = self.ident(); self.eat_op("("); let cols = self.list_of_idents(); self.eat_op(")"); self.eat_kw("VALUES"); let vals = self.values_list(); return Statement::Insert(table, cols, vals); }
            "SELECT" => { return self.parse_select(); }
            "UPDATE" => { let _ = self.next(); let table = self.ident(); self.eat_kw("SET"); let assigns = self.update_assignments(); let cond = self.opt_where(); return Statement::Update(table, assigns, cond); }
            "DELETE" => { let _ = self.next(); self.eat_kw("FROM"); let table = self.ident(); let cond = self.opt_where(); return Statement::Delete(table, cond); }
            "COMMIT" => { let _ = self.next(); return Statement::Commit; }
            "ROLLBACK" => { let _ = self.next(); return Statement::Rollback; }
            "DESCRIBE" | "DESC" | "EXPLAIN" => { let _ = self.next(); let name = self.ident(); return Statement::Describe(name); }
            "SHOW" => { let _ = self.next(); let kind = self.opt_kind(); let name = self.opt_name(); return Statement::Show(kind, name); }
            _ => Statement::Empty,
        }
    }

    fn ident(&mut self) -> String {
        match self.next() { Tok::Ident(s) => s, _ => String::new() }
    }
    fn opt_kind(&mut self) -> Option<String> {
        if self.is_kw("TABLES") || self.is_kw("DATABASES") { match self.next() { Tok::Ident(k) => Some(k.to_uppercase()), _ => None } } else { None }
    }
    fn opt_name(&mut self) -> Option<String> {
        if matches!(self.peek(), Tok::Ident(_)) { Some(self.ident()) } else { None }
    }
    fn column_type(&mut self) -> ColTy {
        if self.eat_kw("INT") || self.eat_kw("INTEGER") { ColTy::Int }
        else if self.eat_kw("FLOAT") || self.eat_kw("REAL") { ColTy::Float }
        else if self.eat_kw("VARCHAR") || self.eat_kw("CHAR") || self.eat_kw("TEXT") || self.eat_kw("STRING") { ColTy::Text }
        else { ColTy::Text }
    }
    fn parse_create_table(&mut self) -> Statement {
        // parse() consumed CREATE and TABLE; we are at the table name.
        let name = self.ident();
        let mut cols = Vec::new();
        self.eat_op("(");
        while !self.at_op(")") && !matches!(self.peek(), Tok::Eof) {
            let cname = self.ident();
            let ty = if self.eat_kw("INT") || self.eat_kw("INTEGER") { ColTy::Int } else if self.eat_kw("FLOAT") || self.eat_kw("REAL") { ColTy::Float } else if self.eat_kw("VARCHAR") || self.eat_kw("CHAR") || self.eat_kw("TEXT") || self.eat_kw("STRING") { ColTy::Text } else { ColTy::Text };
            let len = if self.at_op("(") { let _ = self.next(); let l = match self.next() { Tok::Number(v) => v, _ => 0 }; self.eat_op(")"); l } else { 0 };
            cols.push(Column { name: cname, ty, len: len as usize });
            if !self.eat_op(",") { break; }
        }
        self.eat_op(")");
        let constraint = if self.is_kw("PRIMARY") { let _ = self.next(); Some(String::new()) } else { None };
        let _ = constraint;
        Statement::CreateTable(name, cols)
    }
    fn parse_create_index(&mut self) -> Statement {
        let name = self.ident();
        self.eat_kw("ON");
        let table = self.ident();
        self.eat_op("(");
        let col = self.ident();
        self.eat_op(")");
        let _ = table;
        Statement::CreateIndex(name, table, col)
    }
    fn values_list(&mut self) -> Vec<Vec<Expr>> {
        let mut rows = Vec::new();
        loop {
            self.eat_op("(");
            let mut row = Vec::new();
            if !self.at_op(")") {
                loop {
                    row.push(self.expr());
                    if !self.eat_op(",") { break; }
                }
            }
            self.eat_op(")");
            rows.push(row);
            if !self.eat_op(",") { break; }
        }
        rows
    }
    fn list_of_idents(&mut self) -> Vec<String> {
        let mut v = Vec::new();
        if self.eat_op("(") {
            while !self.at_op(")") && !matches!(self.peek(), Tok::Eof) {
                v.push(self.ident());
                if !self.eat_op(",") { break; }
            }
            self.eat_op(")");
        }
        v
    }
    fn parse_select(&mut self) -> Statement {
        self.next(); // SELECT
        let mut cols = Vec::new();
        let mut select_exprs = Vec::new();
        if self.eat_op("*") {
            cols.push("*".to_string());
            select_exprs.push(Expr::Lit(Value::Text("*".into())));
        } else {
            loop {
                let e = self.expr();
                let mut name = e.to_string();
                if self.eat_kw("AS") { name = self.ident(); }
                else if !matches!(self.peek(), Tok::Ident(s) if ["FROM","WHERE","ORDER","LIMIT","GROUP","HAVING","UNION"].contains(&s.as_str())) && matches!(self.peek(), Tok::Ident(_)) {
                    name = self.ident();
                }
                cols.push(name.clone());
                select_exprs.push(e);
                if !self.eat_op(",") { break; }
            }
        }
        let mut tables = vec!["DUAL".to_string()];
        let mut joins: Vec<(String, String, String)> = Vec::new(); // (lhs_table, lhs_col, rhs_col)
        if self.eat_kw("FROM") {
            tables.push(self.ident());
            loop {
                if self.eat_kw("JOIN") {
                    let t = self.ident();
                    if self.eat_kw("INNER") || self.eat_kw("LEFT") { let _ = self.next(); }
                    if self.eat_kw("JOIN") { }
                    let on_col = if self.eat_kw("ON") { self.ident() } else { "id".to_string() };
                    joins.push((tables.last().unwrap().clone(), tables[0].clone(), on_col));
                } else { break; }
            }
        }
        let join_on = if joins.len() == 1 { Some((joins[0].0.clone(), joins[0].1.clone(), joins[0].2.clone())) } else { None };
        let mut where_expr = None;
        let mut order: Option<(String, bool)> = None;
        let mut limit: Option<i64> = None;
        loop {
            if self.eat_kw("WHERE") { where_expr = Some(self.comparison()); continue; }
            if self.eat_kw("ORDER") { self.eat_kw("BY"); let c = self.ident(); let asc = if self.eat_kw("ASC") { true } else if self.eat_kw("DESC") { false } else { true }; order = Some((c, asc)); continue; }
            if self.eat_kw("LIMIT") { limit = Some(match self.next() { Tok::Number(v) => v, _ => 0 }); continue; }
            break;
        }
        Statement::Select { tables, join_on, cols, select_exprs, where_expr, order, limit }
    }
    fn opt_where(&mut self) -> Option<Expr> {
        if self.eat_kw("WHERE") { Some(self.comparison()) } else { None }
    }
    fn update_assignments(&mut self) -> Vec<(String, Expr)> {
        let mut v = Vec::new();
        loop {
            let c = self.ident();
            self.eat_op("=");
            v.push((c, self.expr()));
            if !self.eat_op(",") { break; }
        }
        v
    }
    // ---- expressions ----
    fn comparison(&mut self) -> Expr {
        let mut left = self.additive();
        loop {
            if self.eat_kw("AND") { left = Expr::Bin { op: "and".into(), left: Box::new(left), right: Box::new(self.additive()) }; }
            else if self.eat_kw("OR") { left = Expr::Bin { op: "or".into(), left: Box::new(left), right: Box::new(self.additive()) }; }
            else if matches!(self.peek(), Tok::Op(o) if matches!(o.as_str(), "=" | "!=" | "<>" | "<" | ">" | "<=" | ">=")) {
                let op = self.next().to_string();
                let right = self.additive();
                left = Expr::Bin { op, left: Box::new(left), right: Box::new(right) };
            } else { break; }
        }
        left
    }
    fn additive(&mut self) -> Expr {
        let mut left = self.multiplicative();
        loop {
            if matches!(self.peek(), Tok::Op(o) if matches!(o.as_str(), "+" | "-")) {
                let op = self.next().to_string();
                left = Expr::Bin { op, left: Box::new(left), right: Box::new(self.multiplicative()) };
            } else { break; }
        }
        left
    }
    fn multiplicative(&mut self) -> Expr {
        let mut left = self.unary();
        loop {
            if matches!(self.peek(), Tok::Op(o) if matches!(o.as_str(), "*" | "/")) {
                let op = self.next().to_string();
                left = Expr::Bin { op, left: Box::new(left), right: Box::new(self.unary()) };
            } else { break; }
        }
        left
    }
    fn unary(&mut self) -> Expr {
        if matches!(self.peek(), Tok::Op(o) if matches!(o.as_str(), "-" | "+")) {
            let op = self.next().to_string();
            return Expr::Un { op, inner: Box::new(self.unary()) };
        }
        if self.at_op("(") {
            let _ = self.next();
            let e = self.comparison();
            self.eat_op(")");
            return e;
        }
        self.expr()
    }
    fn expr(&mut self) -> Expr {
        match self.next() {
            Tok::Number(n) => Expr::Lit(Value::Int(n)),
            Tok::Float(f) => Expr::Lit(Value::Float(f)),
            Tok::Str(s) => Expr::Lit(Value::Text(s)),
            Tok::Ident(s) => {
                if self.at_op("(") {
                    let _ = self.next();
                    let mut args = Vec::new();
                    if !self.at_op(")") {
                        loop { args.push(self.comparison()); if !self.eat_op(",") { break; } }
                    }
                    self.eat_op(")");
                    Expr::Call { name: s, args }
                } else {
                    Expr::Col(s)
                }
            }
            Tok::Punct(_) => Expr::Lit(Value::Null),
            Tok::Op(_) => Expr::Lit(Value::Null),
            Tok::Eof => Expr::Lit(Value::Null),
        }
    }
}
