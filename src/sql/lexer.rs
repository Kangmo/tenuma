// lexer.rs — SQL lexer written from scratch.
#![allow(dead_code)]

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Ident(String),
    Number(i64),
    Float(f64),
    Str(String),
    Op(String),
    Punct(char),
    Eof,
}

pub struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
    line: usize,
}

impl<'a> Lexer<'a> {
    pub fn new(src: &'a str) -> Self {
        Lexer { src: src.as_bytes(), pos: 0, line: 1 }
    }
    pub fn a(&self) -> char { self.src.get(self.pos).map(|&b| b as char).unwrap_or('\0') }
    fn peek(&self, k: usize) -> char { self.src.get(self.pos + k).map(|&b| b as char).unwrap_or('\0') }

    fn skip_ws(&mut self) {
        while self.pos < self.src.len() {
            let c = self.a();
            if c.is_ascii_whitespace() {
                if c == '\n' { self.line += 1; }
                self.pos += 1;
            } else { break; }
        }
    }

    pub fn tokens(mut self) -> Vec<Tok> {
        let mut out = Vec::new();
        loop {
            self.skip_ws();
            if self.pos >= self.src.len() {
                out.push(Tok::Eof);
                break;
            }
            let c = self.a();
            if c.is_ascii_alphabetic() || c == '_' {
                let start = self.pos;
                while self.pos < self.src.len() && (self.a().is_ascii_alphanumeric() || self.a() == '_') {
                    self.pos += 1;
                }
                out.push(Tok::Ident(String::from_utf8_lossy(&self.src[start..self.pos]).into_owned()));
            } else if c.is_ascii_digit() || (c == '.' && self.peek(1).is_ascii_digit()) {
                let start = self.pos;
                if c == '.' {
                    self.pos += 1;
                }
                while self.pos < self.src.len() && (self.a().is_ascii_digit() || self.a() == '.') {
                    self.pos += 1;
                }
                let text = String::from_utf8_lossy(&self.src[start..self.pos]).to_string();
                if text.contains('.') {
                    out.push(Tok::Float(text.parse().unwrap_or(0.0)));
                } else {
                    out.push(Tok::Number(text.parse().unwrap_or(0)));
                }
            } else if c == '\'' {
                let start = self.pos;
                self.pos += 1;
                let mut s = String::new();
                while self.pos < self.src.len() && self.a() != '\'' {
                    if self.a() == '\\' && self.pos + 1 < self.src.len() {
                        self.pos += 1;
                        s.push(self.a());
                    } else {
                        s.push(self.a());
                    }
                    self.pos += 1;
                }
                if self.pos < self.src.len() { self.pos += 1; }
                out.push(Tok::Str(s));
            } else if c == '-' && self.peek(1) == '-' {
                while self.pos < self.src.len() && self.a() != '\n' { self.pos += 1; }
            } else {
                // operators
                let ops = ["<=", ">=", "<>", "!=", "==", "||", "!="];
                let mut matched = false;
                for op in ops {
                    if self.src[self.pos..].starts_with(op.as_bytes()) {
                        self.pos += op.len();
                        out.push(Tok::Op(op.to_string()));
                        matched = true;
                        break;
                    }
                }
                if !matched {
                    self.pos += 1;
                    out.push(Tok::Punct(c));
                }
            }
        }
        out
    }
}

impl std::fmt::Display for Tok {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Tok::Ident(s) => write!(f, "{}", s),
            Tok::Number(n) => write!(f, "{}", n),
            Tok::Float(n) => write!(f, "{}", n),
            Tok::Str(s) => write!(f, "'{}'", s),
            Tok::Op(s) => write!(f, "{}", s),
            Tok::Punct(c) => write!(f, "{}", c),
            Tok::Eof => write!(f, "EOF"),
        }
    }
}
