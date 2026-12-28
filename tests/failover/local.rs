//! Cross actual standalone CLI lifetimes with no shared catalog or plan cache.
use super::*;
use std::process::Stdio;

fn shell(dir: &Cluster, script: &str) -> String {
    let mut child = Command::new(ORACLE)
        .args(["--sql", "--numa", "off", "-d"])
        .arg(&dir.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn restart_keeps_composite_references_checks_and_defaults() {
    let dir = Cluster::new("local-keys");
    let created = shell(&dir, "create table p(a int,b int,primary key(a,b))
create table c(id int primary key,x int,y int,v int default 12 check(v>0), foreign key(x,y) references p(a,b))
insert into p values(2,3)
insert into c(id,x,y) values(1,2,3)
");
    assert_eq!(created.matches("1 row inserted").count(), 2, "{created}");
    let path = dir.0.join("db.json");
    let saved = fs::read(&path).unwrap();
    let rejected = shell(
        &dir,
        "insert into c(id,x,y) values(2,2,9)
delete from p
insert into p values(2,3)
insert into c values(3,2,3,-1)
",
    );
    let codes: Vec<_> = rejected
        .lines()
        .map(|s| s.split(':').next().unwrap())
        .collect();
    assert_eq!(codes, ["ORA-02291", "ORA-02291", "ORA-00001", "ORA-02290"]);
    assert_eq!(fs::read(&path).unwrap(), saved);
    let edited = shell(
        &dir,
        "insert into c(id,x,y) values(2,2,null)
begin
update p set b=5
commit
update c set y=5 where id=1
commit
begin
delete from c
",
    );
    assert_eq!(edited.matches("ORA-").count(), 1, "{edited}");
    assert!(
        edited.contains("ORA-02291") && edited.contains("Commit"),
        "{edited}"
    );
    let rows = shell(&dir, "select v from c\ndelete from p\n");
    assert_eq!(rows.matches("12.000000000000000").count(), 2, "{rows}");
    assert!(rows.contains("ORA-02291"), "{rows}");
}

#[test]
fn legacy_columns_and_quoted_text_survive_upgrade() {
    let dir = Cluster::new("local-legacy");
    let data = r#"{"Z":{"name":"Z","cols":[["N",0,0,7],["L",2,30]],"rows":[[7,"a,b]안녕"]]}}"#;
    fs::write(dir.0.join("db.json"), data).unwrap();
    for id in [8, 9] {
        let rows = shell(&dir, &format!("select * from z\ninsert into z values(7,'bad')\ninsert into z values({id},'fine')\n"));
        assert!(rows.contains("a,b]안녕"), "{rows}");
        assert!(rows.contains("ORA-00001"), "{rows}");
        assert!(rows.contains("1 row inserted"), "{rows}");
    }
}

#[test]
fn refuses_invalid_input_before_startup() {
    let dir = Cluster::new("local-invalid");
    for (name, data) in [
        (
            "db.json",
            r#"{"Z":{"name":"Z","cols":[],"rows":[],"version":9}}"#,
        ),
        (
            "db.json",
            r#"{"Z":{"name":"Z","cols":[],"rows":[],"version":1}}"#,
        ),
        (
            "db.json",
            r#"{"Z":{"name":"Z","cols":[["X",0,0]],"rows":[[]]}}"#,
        ),
        ("db.json", r#"{"Z":{"name":"Z","cols":[],"rows":[]"#),
        ("journal.json", "{"),
    ] {
        let path = dir.0.join(name);
        fs::write(&path, data).unwrap();
        for mode in ["--sql", "-srvr"] {
            let output = Command::new("timeout")
                .args(["4", ORACLE, mode, "--numa", "off", "-d"])
                .arg(&dir.0)
                .output()
                .unwrap();
            let diagnostic = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.code(), Some(2), "{diagnostic}");
            assert!(diagnostic.contains(name), "{diagnostic}");
            assert_eq!(fs::read_to_string(&path).unwrap(), data);
            assert!(!dir.0.join("db.json").exists() || name == "db.json");
        }
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn key_bindings_cannot_disappear_on_disk_or_during_schema_changes() {
    let dir = Cluster::new("local-binding");
    let script = "create table p(a int,b int,primary key(a,b))
create table c(x int,y int,foreign key(x,y) references p)
insert into p values(2,3)
insert into c values(2,3)
";
    let created = shell(&dir, script);
    assert_eq!(created.matches("1 row inserted").count(), 2, "{created}");
    let path = dir.0.join("db.json");
    let saved = fs::read_to_string(&path).unwrap();
    let mut store = oracle_rust::store::Store::new(&dir.0);
    store.load().unwrap();
    let before = store.db.table("c").unwrap() as *const _;
    for (field, bad) in [
        (r#""cols":["X","Y"]"#, r#""cols":["LOST","Y"]"#),
        (r#""ref_cols":[]"#, r#""ref_cols":["A"]"#),
        (r#""primary_key":["A","B"]"#, r#""primary_key":["B","B"]"#),
        (r#""rows":[[2,3]]"#, r#""rows":[[2,9]]"#),
    ] {
        let damaged = saved.replacen(field, bad, 1);
        assert_ne!(damaged, saved);
        fs::write(&path, &damaged).unwrap();
        assert!(store.load().is_err(), "{damaged}");
        assert_eq!(store.db.table("c").unwrap() as *const _, before);
    }
    fs::write(&path, &saved).unwrap();
    fs::write(dir.0.join("journal.json"), "{").unwrap();
    assert!(store.load().is_err());
    assert_eq!(store.db.table("c").unwrap() as *const _, before);
    fs::remove_file(dir.0.join("journal.json")).unwrap();
    drop(store);
    let result = shell(
        &dir,
        "alter table c rename column x to lost\ndelete from p\n",
    );
    assert_eq!(result.matches("ORA-").count(), 2, "{result}");
    assert_eq!(fs::read_to_string(&path).unwrap(), saved);
}

#[test]
fn standalone_fences_writers_and_discards_an_open_transaction_on_kill() {
    use std::io::{BufRead, BufReader};

    let dir = Cluster::new("local-kill");
    assert!(shell(
        &dir,
        "create table t(id int primary key)\ninsert into t values(1)\n"
    )
    .contains("1 row inserted"));
    let mut writer = Member(
        Command::new(ORACLE)
            .args(["--sql", "--numa", "off", "-d"])
            .arg(&dir.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let input = writer.0.stdin.as_mut().unwrap();
    writeln!(input, "begin\ninsert into t values(2)").unwrap();
    let mut replies = BufReader::new(writer.0.stdout.take().unwrap());
    let mut reply = String::new();
    replies.read_line(&mut reply).unwrap();
    replies.read_line(&mut reply).unwrap();
    assert_eq!(reply, "Begin\n1 row inserted\n");

    let contender = Command::new(ORACLE)
        .args(["--sql", "--numa", "off", "-d"])
        .arg(&dir.0)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(contender.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&contender.stderr).contains("already in use"));

    drop(writer);
    let pending = dir.0.join("db.json.next");
    fs::write(&pending, "{partial").unwrap();
    assert!(shell(&dir, "select * from t\n").contains("1 rows selected"));
    assert!(shell(&dir, "insert into t values(3)\n").contains("1 row inserted"));
    assert!(!pending.exists());
    let recovered = shell(&dir, "select * from t order by id\n");
    assert!(recovered.contains("2 rows selected") && recovered.contains("\n3.000000000000000"));
    assert!(!recovered.contains("\n2.000000000000000"), "{recovered}");
}

#[test]
#[ignore = "requires Linux strace syscall fault injection"]
fn standalone_publication_errors_recover_a_complete_snapshot() {
    for (operation, target, error, renamed) in [
        ("write", "db.json.next", "ENOSPC", false),
        ("fsync", "db.json.next", "EIO", false),
        ("rename", "db.json.next", "EIO", false),
        ("fsync", ".", "EIO", true),
    ] {
        let dir = Cluster::new("local-fault");
        assert!(shell(
            &dir,
            "create table t(id int primary key)\ninsert into t values(1)\n"
        )
        .contains("1 row inserted"));
        let root = dir.0.canonicalize().unwrap();
        let trace = root.join("trace");
        let fault = format!("inject={operation}:error={error}:when=1");
        let mut child = Command::new("strace")
            .args([
                "-qq",
                "-y",
                "-e",
                "trace=write,fsync,rename",
                "-e",
                &fault,
                "-P",
            ])
            .arg(if target == "." {
                root.clone()
            } else {
                root.join(target)
            })
            .arg("-o")
            .arg(&trace)
            .arg(ORACLE)
            .args(["--sql", "--numa", "off", "-d"])
            .arg(&root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        write!(
            child.stdin.take().unwrap(),
            "begin\ninsert into t values(2)\ncommit\nselect * from t\n"
        )
        .unwrap();
        let outcome = child.wait_with_output().unwrap();
        let log = fs::read_to_string(trace).unwrap();
        assert_eq!(
            log.matches("(INJECTED)").count(),
            1,
            "{operation} {target}: {log}"
        );
        assert_eq!(outcome.status.code(), Some(2), "{log}");
        let reply = String::from_utf8(outcome.stdout).unwrap();
        assert!(
            reply.contains("ORA-01114")
                && !reply.contains("Commit")
                && !reply.contains("rows selected"),
            "{reply}"
        );
        let present = if renamed { 2 } else { 1 };
        let recovered = shell(&dir, "select * from t order by id\n");
        assert!(
            recovered.contains(&format!("{present} rows selected")),
            "{recovered}"
        );
        assert!(shell(&dir, "insert into t values(3)\n").contains("1 row inserted"));
    }
}
