use oracle_rust::sql::{
    batch::parse_batch,
    lexer::{Lexer, Tok},
    run_sql_with,
};
use oracle_rust::store::Store;

#[test]
fn exponent_literals_preserve_value_and_plsql_range_tokens() {
    let tokens = Lexer::new("1e3 3E-2 5. .25 1.2E+2 1..3 0xff").tokens();
    assert_eq!(
        tokens,
        vec![
            Tok::Float(1000.),
            Tok::Float(0.03),
            Tok::Float(5.),
            Tok::Float(0.25),
            Tok::Float(120.),
            Tok::Number(1),
            Tok::Op("..".into()),
            Tok::Number(3),
            Tok::Number(255),
            Tok::Eof
        ]
    );
    let mut store = Store::memory();
    let sql = "select 1e3 as value, 3E-2 as rate from dual";
    let result = run_sql_with(sql, &mut store);
    assert!(
        result.contains("1000.000000000000000 | 0.030000000000000"),
        "{result}"
    );
}

#[test]
fn quoted_utf8_and_escaped_delimiters_survive_lexing() {
    let tokens = Lexer::new(r#"N'서울' '안녕''世界' "열""이름" '🍵' /*서울*/ 'ok'"#).tokens();
    assert_eq!(
        tokens,
        vec![
            Tok::Str("서울".into()),
            Tok::Str("안녕'世界".into()),
            Tok::QuotedIdent("열\"이름".into()),
            Tok::Str("🍵".into()),
            Tok::Str("ok".into()),
            Tok::Eof
        ]
    );
    let mut store = Store::memory();
    let result = run_sql_with("begin dbms_output.put_line(N'서울''역'); end;", &mut store);
    assert!(result.contains("서울'역"), "{result}");
}

#[test]
fn invalid_literals_cannot_write_or_compile_as_zero() {
    let mut db = Store::memory();
    run_sql_with("create table t (amount number)", &mut db);
    for (literal, expected) in [
        ("1.2.3", "ORA-01722"),
        ("1e+", "ORA-01722"),
        ("0x", "ORA-01722"),
        ("0xffffffffffffffffffff", "ORA-01426"),
        ("9999999999999999999999999999", "ORA-01426"),
        ("1e500", "ORA-01426"),
        ("1.0e-999", "ORA-01426"),
        ("'broken", "ORA-01756"),
        ("N'unclosed", "ORA-01756"),
        ("\"oops", "ORA-01740"),
        ("5 /* never closed", "ORA-01742"),
    ] {
        let sql = format!("insert into t values({literal})");
        let result = run_sql_with(&sql, &mut db);
        assert!(result.starts_with(expected), "{sql} -> {result}");
        let bad = parse_batch(&["insert into t values (5)", &sql], 2);
        assert!(matches!(bad,Err(ref e) if e.starts_with(expected)), "{sql}");
    }
    assert!(db.db.table("t").unwrap().rows.is_empty());
}
