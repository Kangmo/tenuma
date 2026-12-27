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

#[test]
fn packed_counts_track_versions_thresholds_and_lane_boundaries() {
    let values = (0..101)
        .map(|i| format!("({},{i})", i % 2))
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "create table stock(branch int, qty int)\ninsert into stock values {values}\n\
         select count(*) as low from stock where branch=1 and qty<51\n\
         select count(*) as low from stock where branch=1 and qty<=51\n\
         select count(*) as low from stock where branch=0 and qty>=98\n\
         select count(*) as low from stock where branch=0 and qty>98\n\
         savepoint before_update\nupdate stock set qty=4 where qty=100\n\
         select count(*) as low from stock where branch=0 and qty>=98\nrollback to before_update\n\
         select count(*) as low from stock where branch=0 and qty>=98\n\
         insert into stock values (0,108)\n\
         select count(*) as low from stock where branch=0 and qty>=98\n\
         insert into stock values (0,null)\n\
         select count(*) as low from stock where branch=0 and qty>=98\n\
         select count(*) as low from stock where qty=5 and branch<2\n"
    );
    let (out, trace) = execute(&sql);
    let counts: Vec<_> = out
        .split("LOW\n")
        .skip(1)
        .map(|s| s.lines().next().unwrap())
        .collect();
    assert_eq!(
        counts,
        ["25", "26", "2", "1", "1", "2", "3", "3", "1"],
        "{out}"
    );
    assert_eq!(
        trace.matches("sql-native: packed-count").count(),
        7,
        "{trace}"
    );
    assert_eq!(
        trace.matches("sql-native: resident bytes=").count(),
        2,
        "{trace}"
    );
}

#[test]
fn ordered_resident_reads_preserve_nulls_ties_and_invalid_keys() {
    let (out, trace) = execute(include_str!("fixtures/resident-ordered.sql"));
    let ids: Vec<_> = out
        .lines()
        .filter_map(|line| {
            let (id, _) = line.split_once(" | ")?;
            id.parse::<f64>().ok().map(|n| n as i32)
        })
        .collect();
    assert_eq!(ids, [71, 18, 90, 7, 71, 18, 71, 7, 90, 25], "{out}");
    assert!(out.contains("WINNER | SCORE") && out.contains("0 rows selected."));
    assert!(out.contains("ORA-00904: invalid identifier: 2"), "{out}");
    assert_eq!(
        trace.matches("sql-native: resident-order").count(),
        6,
        "{trace}"
    );
    assert_eq!(trace.matches("sql-native: pipeline").count(), 1, "{trace}");
}
