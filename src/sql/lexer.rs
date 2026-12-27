// lexer.rs — SQL lexer written from scratch.
#![allow(dead_code)]

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Ident(String),
    /// Double-quoted identifier: case preserved (Oracle quoted identifiers).
    QuotedIdent(String),
    Number(i64),
    Float(f64),
    Str(String),
    Op(String),
    Punct(char),
    Error(&'static str),
    Eof,
}

pub struct Lexer<'a> {
    text: &'a str,
    src: &'a [u8],
    pos: usize,
    line: usize,
}

impl<'a> Lexer<'a> {
    pub fn new(src: &'a str) -> Self {
        Lexer {
            text: src,
            src: src.as_bytes(),
            pos: 0,
            line: 1,
        }
    }
    pub fn a(&self) -> char {
        self.src.get(self.pos).map(|&b| b as char).unwrap_or('\0')
    }
    fn peek(&self, k: usize) -> char {
        self.src
            .get(self.pos + k)
            .map(|&b| b as char)
            .unwrap_or('\0')
    }

    fn skip_ws(&mut self) {
        while self.pos < self.src.len() {
            let c = self.a();
            if c.is_ascii_whitespace() {
                if c == '\n' {
                    self.line += 1;
                }
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    // Numeric syntax is ASCII, so the byte offsets also delimit UTF-8.
    fn number(&mut self) -> Result<Tok, &'static str> {
        const INVALID: &str = "ORA-01722: invalid number";
        const RANGE: &str = "ORA-01426: numeric overflow or underflow";
        let start = self.pos;
        if self.a() == '0' && matches!(self.peek(1), 'x' | 'X') {
            self.pos += 2;
            let digits = self.pos;
            while self.a().is_ascii_hexdigit() {
                self.pos += 1;
            }
            if self.pos == digits || self.a().is_ascii_alphabetic() {
                return Err(INVALID);
            }
            let value = i64::from_str_radix(&self.text[digits..self.pos], 16).map_err(|_| RANGE)?;
            return Ok(Tok::Number(value));
        }
        while self.a().is_ascii_digit() {
            self.pos += 1;
        }
        // Leave both dots for a PL/SQL range such as 1..3.
        let decimal = self.a() == '.' && self.peek(1) != '.';
        if decimal {
            self.pos += 1;
            while self.a().is_ascii_digit() {
                self.pos += 1;
            }
        }
        let mantissa_end = self.pos;
        let exponent = matches!(self.a(), 'e' | 'E');
        if exponent {
            self.pos += 1;
            if matches!(self.a(), '+' | '-') {
                self.pos += 1;
            }
            if !self.a().is_ascii_digit() {
                return Err(INVALID);
            }
            while self.a().is_ascii_digit() {
                self.pos += 1;
            }
        }
        if self.a() == '.' && self.peek(1).is_ascii_digit() {
            return Err(INVALID);
        }
        let token = &self.text[start..self.pos];
        if !decimal && !exponent {
            return token.parse().map(Tok::Number).map_err(|_| RANGE);
        }
        let value = token.parse::<f64>().map_err(|_| INVALID)?;
        if !value.is_finite()
            || (value == 0.0
                && self.src[start..mantissa_end]
                    .iter()
                    .any(|c| matches!(c, b'1'..=b'9')))
        {
            return Err(RANGE);
        }
        Ok(Tok::Float(value))
    }

    fn quoted(&mut self, delimiter: u8) -> Result<Tok, &'static str> {
        let mut value = String::new();
        self.pos += 1;
        loop {
            let start = self.pos;
            while let Some(&byte) = self.src.get(self.pos) {
                if byte == delimiter {
                    break;
                }
                self.pos += 1;
            }
            if self.pos == self.src.len() {
                return Err(if delimiter == b'"' {
                    "ORA-01740: missing double quote in identifier"
                } else {
                    "ORA-01756: quoted string not properly terminated"
                });
            }
            // Slice only at ASCII delimiters, including for national strings.
            value.push_str(&self.text[start..self.pos]);
            self.pos += 1;
            if self.src.get(self.pos) != Some(&delimiter) {
                break;
            }
            value.push(delimiter as char);
            self.pos += 1;
        }
        Ok(if delimiter == b'"' {
            Tok::QuotedIdent(value)
        } else {
            Tok::Str(value)
        })
    }

    pub fn tokens(mut self) -> Vec<Tok> {
        match self.scan() {
            Ok(tokens) => tokens,
            // Discard every prefix token, including a complete-looking DML
            // statement before an unterminated comment.
            Err(error) => vec![Tok::Error(error), Tok::Eof],
        }
    }

    fn scan(&mut self) -> Result<Vec<Tok>, &'static str> {
        let mut out = Vec::new();
        loop {
            self.skip_ws();
            if self.pos >= self.src.len() {
                out.push(Tok::Eof);
                return Ok(out);
            }
            let c = self.a();
            if matches!(c, 'N' | 'n') && self.peek(1) == '\'' {
                self.pos += 1;
                out.push(self.quoted(b'\'')?);
            } else if matches!(c, '\'' | '"') {
                out.push(self.quoted(c as u8)?);
            } else if c.is_ascii_alphabetic() || c == '_' {
                let start = self.pos;
                while self.a().is_ascii_alphanumeric() || self.a() == '_' {
                    self.pos += 1;
                }
                out.push(Tok::Ident(self.text[start..self.pos].to_ascii_uppercase()));
            } else if c.is_ascii_digit() || (c == '.' && self.peek(1).is_ascii_digit()) {
                out.push(self.number()?);
            } else if c == '/' && self.peek(1) == '*' {
                self.pos += 2;
                while self.pos + 1 < self.src.len() && !(self.a() == '*' && self.peek(1) == '/') {
                    if self.a() == '\n' {
                        self.line += 1;
                    }
                    self.pos += 1;
                }
                if self.pos + 1 >= self.src.len() {
                    return Err("ORA-01742: comment not terminated properly");
                }
                self.pos += 2;
            } else if c == '-' && self.peek(1) == '-' {
                while self.pos < self.src.len() && self.a() != '\n' {
                    self.pos += 1;
                }
            } else {
                let width = match (c, self.peek(1)) {
                    (':' | '<' | '>' | '!' | '=', '=')
                    | ('.', '.')
                    | ('<', '>')
                    | ('|', '|')
                    | ('*', '*') => 2,
                    ('<' | '>' | '*' | '/' | '%' | '=' | '+' | '-', _) => 1,
                    _ => 0,
                };
                if width > 0 {
                    out.push(Tok::Op(self.text[self.pos..self.pos + width].to_owned()));
                    self.pos += width;
                } else {
                    if !c.is_ascii() {
                        return Err("ORA-00911: invalid character");
                    }
                    self.pos += 1;
                    out.push(Tok::Punct(c));
                }
            }
        }
    }
}

impl std::fmt::Display for Tok {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Tok::Ident(s) => write!(f, "{}", s),
            Tok::QuotedIdent(s) => write!(f, "\"{}\"", s),
            Tok::Number(n) => write!(f, "{}", n),
            Tok::Float(n) => write!(f, "{}", n),
            Tok::Str(s) => write!(f, "'{}'", s),
            Tok::Op(s) => write!(f, "{}", s),
            Tok::Punct(c) => write!(f, "{}", c),
            Tok::Error(message) => f.write_str(message),
            Tok::Eof => write!(f, "EOF"),
        }
    }
}
