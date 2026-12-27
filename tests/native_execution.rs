use std::io::Write;
use std::process::{Command, Stdio};

fn execute(sql: &str) -> (String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_oracle"))
        .args(["--sql", "--memory", "--numa", "off"])
        .env("ORACLE_PLSQL_TRACE", "1")
        .env("ORACLE_SQL_TRACE", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(sql.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let trace = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{trace}");
    (String::from_utf8(output.stdout).unwrap(), trace)
}
#[test]
fn compiled_procedural_branches_and_default_arguments() {
    let (out, trace) = execute(include_str!("fixtures/native-expr.sql"));
    assert_eq!(
        out.trim(),
        "HI!\nhit\ncase\ncaught\nFunction created\ncall=6"
    );
    assert!(trace.contains("plsql-native: expression bytes="), "{trace}");
}
