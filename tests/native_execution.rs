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
#[test]
fn compiled_statements_pipeline_and_typed_expressions() {
    let (out, trace) = execute(include_str!("fixtures/native-sql.sql"));
    assert!(
        !out.contains("ORA-")
            && out.contains("AB!")
            && out.contains("missing")
            && out.contains("xy!"),
        "{out}"
    );
    assert_eq!(trace.matches("sql-native: statement").count(), 7, "{trace}");
    assert!(
        trace.contains("sql-native: pipeline") && trace.contains("sql-native: expression"),
        "{trace}"
    );
}

#[test]
fn zero_with_ties_never_reads_a_negative_cutoff() {
    let (out, trace) = execute("select 1 as n from dual order by n fetch first 0 rows with ties\n");
    assert_eq!(out.trim(), "0 rows selected.", "{trace}");
}

#[test]
fn generated_write_loops_and_compound_plan() {
    let (out, trace) = execute(include_str!("fixtures/mutations.sql"));
    assert!(out.contains("4 rows selected.\nV\na\nB\nd\ne"), "{out}");
    assert_eq!(trace.matches("sql-native: mutation").count(), 3, "{trace}");
    assert_eq!(trace.matches("sql-native: compound").count(), 1, "{trace}");
}

#[test]
fn window_and_prior_read_compiled_input_slots() {
    let (out, trace) = execute(include_str!("fixtures/analytics.sql"));
    assert!(
        out.contains("ID | LEVEL") && out.contains(" | 11\n") && out.contains(" | 13\n"),
        "{out}"
    );
    assert!(trace.contains("sql-native: inputs=1"), "{trace}");
}

#[test]
fn resident_machine_loop_rebinds_columns_and_literals() {
    let (out, trace) = execute(include_str!("fixtures/resident-point.sql"));
    assert!(out.contains("50.000000000000000 | test"), "{out}");
    assert!(out.contains("NULL | NULL"), "{out}");
    assert!(
        out.contains("LOW\n1\n") && out.contains("LOW\n0\n"),
        "{out}"
    );
    assert_eq!(
        trace.matches("sql-native: resident bytes=").count(),
        4,
        "{trace}"
    );
    let (out, trace) = execute(
        "create table t(a int, b int)\ninsert into t values (1,2)\n\
         select a from t where b=2\ndrop table t\ncreate table t(b int, a int)\n\
         insert into t values (2,3)\nselect a from t where b=2\n\
         select a+1 from t where b=2\n",
    );
    assert!(
        out.contains("A\n1.") && out.contains("A\n3.") && out.contains("\n4."),
        "{out}"
    );
    assert_eq!(trace.matches("sql-native: resident bytes=").count(), 2);
    assert!(trace.contains("sql-native: pipeline"));
}
