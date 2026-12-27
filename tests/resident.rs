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
