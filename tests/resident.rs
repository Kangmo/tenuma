use std::io::Write;
use std::process::{Command, Stdio};

fn session(args: &[&str], sql: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_oracle"))
        .arg("--sql")
        .args(args)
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
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn volatile_sessions_are_isolated() {
    let sql = "CREATE TABLE t (id NUMBER)\nINSERT INTO t VALUES (7321)\nSELECT * FROM t\n";
    for args in [&[][..], &["--memory", "--numa", "off"]] {
        assert!(session(args, sql).contains("7321"));
        assert!(session(args, "SELECT * FROM t\n").contains("ORA-00942"));
    }
}

#[test]
fn explicit_directory_survives_restart() {
    let dir = format!("work/resident/restart-{}", std::process::id());
    assert!(!std::path::Path::new(&dir).exists());
    let args = ["-d", &dir];
    session(
        &args,
        "CREATE TABLE t (id NUMBER)\nINSERT INTO t VALUES (713)\n",
    );
    assert!(session(&args, "SELECT * FROM t\n").contains("713"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn rejects_invalid_options_before_startup() {
    for args in [
        &["--numa", "bad"][..],
        &["--numa", "node:4294967295"],
        &["--memory", "-d", "unused"],
        &["--numa"],
        &["-l"],
        &["-d"],
        &["-l", "abc"],
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_oracle"))
            .arg("--sql")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "{args:?}");
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires Linux with NUMA policy syscalls enabled"]
fn linux_kernel_reports_explicit_policy() {
    use std::io::{BufRead, BufReader};
    let node = std::env::var("TEST_NUMA_NODE").unwrap_or_else(|_| "0".to_string());
    for (policy, expected) in [
        (format!("node:{node}"), format!("bind:{node} ")),
        ("interleave".into(), "interleave:".to_string()),
    ] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_oracle"))
            .args(["--sql", "--numa", &policy])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        writeln!(child.stdin.as_mut().unwrap(), "SELECT 1 FROM DUAL").unwrap();
        let mut output = String::new();
        BufReader::new(child.stdout.as_mut().unwrap())
            .read_line(&mut output)
            .unwrap();
        let maps = std::fs::read_to_string(format!("/proc/{}/numa_maps", child.id())).unwrap();
        assert!(child.wait().unwrap().success());
        assert!(output.contains("1 rows selected"));
        assert!(
            maps.lines()
                .any(|line| line.contains(" heap ") && line.contains(&expected)),
            "{maps}"
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn distinct_predicates_do_not_leak_executable_pages() {
    check_jit_growth(|n| format!("UPDATE t SET id=1 WHERE id={n}"));
}

#[cfg(target_os = "linux")]
#[test]
fn distinct_blocks_do_not_leak_executable_pages() {
    check_jit_growth(|n| format!("BEGIN DBMS_OUTPUT.PUT_LINE({n}); END;"));
}

#[cfg(target_os = "linux")]
fn check_jit_growth(sql: impl Fn(usize) -> String) {
    use std::io::{BufRead, BufReader};
    let mut child = Command::new(env!("CARGO_BIN_EXE_oracle"))
        .args(["--sql", "--numa", "off"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = child.id();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut statement = |sql: &str| {
        writeln!(child.stdin.as_mut().unwrap(), "{sql}").unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        assert!(!line.is_empty() && !line.contains("ORA-"), "{line}");
    };
    let executable_bytes = || {
        std::fs::read_to_string(format!("/proc/{pid}/maps"))
            .unwrap()
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let (start, end) = fields.next()?.split_once('-')?;
                if fields.next()? != "r-xp" || fields.count() != 3 {
                    return None;
                }
                Some(
                    usize::from_str_radix(end, 16).unwrap()
                        - usize::from_str_radix(start, 16).unwrap(),
                )
            })
            .sum::<usize>()
    };
    statement("CREATE TABLE t (id NUMBER)");
    statement("INSERT INTO t VALUES (1)");
    let before = executable_bytes();
    for n in 1..=4096 {
        statement(&sql(n));
    }
    let after = executable_bytes();
    assert!(child.wait().unwrap().success());
    assert!(
        after <= before + 4 * 1024 * 1024,
        "retained {} executable bytes",
        after - before
    );
}

#[test]
fn local_transaction_commands_preserve_plsql_blocks() {
    let output = session(
        &["--memory"],
        "create table ledger(id number)
insert into ledger values(1)
savepoint outside
insert into ledger values(2)
BeGiN; -- explicit
rollback to outside
insert into ledger values(3)
begin transaction;
savepoint inner_point
insert into ledger values(4)
rollback to inner_point
select count(*) from ledger
rollback
select count(*) from ledger
start   transaction;
insert into ledger values(5)
commit
rollback
select count(*) from ledger
BEGIN DBMS_OUTPUT.PUT_LINE('block ran'); END;
",
    );
    assert_eq!(
        output,
        concat!(
            "Table LEDGER created\n1 row inserted\nSavepoint OUTSIDE created\n1 row inserted\n",
            "Begin\nORA-01086: savepoint OUTSIDE does not exist\n1 row inserted\n",
            "ORA-01453: transaction already active\nSavepoint INNER_POINT created\n",
            "1 row inserted\nRolled back to savepoint INNER_POINT\n",
            "1 rows selected.\nCOUNT(*)\n3\n\nRollback\n1 rows selected.\nCOUNT(*)\n2\n\n",
            "Begin\n1 row inserted\nCommit\nRollback\n1 rows selected.\nCOUNT(*)\n3\n\n",
            "block ran\n"
        )
    );
}

#[test]
fn local_transaction_close_keeps_only_committed_rows() {
    let dir = format!("work/resident/transaction-{}", std::process::id());
    assert!(!std::path::Path::new(&dir).exists());
    let args = ["-d", &dir];
    let output = session(
        &args,
        "create table t(id int)\nbegin transaction\ninsert into t values(10)\ncommit\n\
         begin;\ninsert into t values(12)\n",
    );
    let reopened = session(&args, "select id from t\n");
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(reopened, "1 rows selected.\nID\n10.000000000000000\n\n");
    assert_eq!(
        output,
        "Table T created\nBegin\n1 row inserted\nCommit\nBegin\n1 row inserted\n"
    );
}
