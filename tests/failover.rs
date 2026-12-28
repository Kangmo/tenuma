// Real processes, real file locks and forced exits. No production database paths.
use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

const ORACLE: &str = env!("CARGO_BIN_EXE_oracle");
struct Member(Child);
impl Drop for Member {
    fn drop(&mut self) {
        let _ = self.0.kill();
        self.0.wait().unwrap();
    }
}
struct Cluster(PathBuf);
impl Drop for Cluster {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
impl Cluster {
    fn new(name: &str) -> Self {
        let path = PathBuf::from(format!("work/{}-{}", name, std::process::id()));
        fs::create_dir_all("work").unwrap();
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn start(&self, member: &str) -> Member {
        Member(
            Command::new(ORACLE)
                .arg("--ha")
                .arg(&self.0)
                .args(["--member", member])
                .spawn()
                .unwrap(),
        )
    }
    fn primary(&self, id: &str, member: &mut Member) -> Client {
        let deadline = Instant::now() + Duration::from_secs(6);
        while Instant::now() < deadline {
            assert_eq!(member.0.try_wait().unwrap(), None, "server exited");
            if let Ok(mut c) = Client::connect(&self.0) {
                if c.sql("STATUS").contains(&format!("member={id} ")) {
                    return c;
                }
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        panic!("no primary");
    }
    fn standby_at(&self, generation: u64) -> Member {
        let log = self.0.join("standby.log");
        let mut member = Member(
            Command::new(ORACLE)
                .arg("--ha")
                .arg(&self.0)
                .args(["--member", "1"])
                .stderr(fs::File::create(&log).unwrap())
                .spawn()
                .unwrap(),
        );
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            assert_eq!(member.0.try_wait().unwrap(), None);
            if fs::read_to_string(&log)
                .unwrap()
                .contains(&format!("standby member=1 generation={generation}\n"))
            {
                return member;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        panic!("standby failed to load the fixture");
    }

    fn rejected(&self, id: &str) {
        let mut m = self.start(id);
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(status) = m.0.try_wait().unwrap() {
                assert!(!status.success());
                return;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(15));
        }
    }
}
struct Client(UnixStream);
impl Client {
    fn connect(root: &Path) -> std::io::Result<Self> {
        let socket = UnixStream::connect(root.join("primary.sock"))?;
        socket.set_read_timeout(Some(Duration::from_secs(3)))?;
        Ok(Self(socket))
    }
    fn sql(&mut self, line: &str) -> String {
        writeln!(self.0, "{line}").unwrap();
        self.receive()
    }
    fn receive(&mut self) -> String {
        let mut len = [0; 8];
        self.0.read_exact(&mut len).unwrap();
        let mut buf = vec![0; u64::from_be_bytes(len) as usize];
        self.0.read_exact(&mut buf).unwrap();
        String::from_utf8(buf).unwrap()
    }
    fn check(&mut self, line: &str, expected: &str) {
        let got = self.sql(line);
        assert!(
            got.contains(expected),
            "{line} expected {expected:?}, got {got:?}"
        );
    }
    fn expect_failed_commit(&mut self, writer: &mut Member) {
        writeln!(self.0, "commit").unwrap();
        assert_eq!(
            self.0.read(&mut [0]).unwrap(),
            0,
            "unexpected commit response"
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while writer.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "primary failed to stop");
            std::thread::yield_now();
        }
        assert_eq!(writer.0.try_wait().unwrap().unwrap().code(), Some(1));
    }
    fn count(&mut self, n: usize) {
        assert_eq!(
            self.sql("select count(*) from t").trim(),
            format!("1 rows selected.\nCOUNT(*)\n{n}")
        );
    }
}

#[test]
fn serializable_transactions() {
    let dir = Cluster::new("transactions");
    let mut primary = dir.start("0");
    let mut a = dir.primary("0", &mut primary);
    dir.rejected("0");
    let mut b = Client::connect(&dir.0).unwrap();
    a.check("create table t(id int primary key)", "created");
    a.check("begin;", "Begin");
    a.check("insert into t values(1)", "inserted");
    b.count(0);
    a.check("savepoint keep", "created");
    a.check("insert into t values(2)", "inserted");
    a.check("rollback to keep", "Rolled back");
    a.count(1);
    a.check("commit", "Commit");
    b.count(1);
    a.check("begin", "Begin");
    b.check("insert into t values(3)", "inserted");
    a.count(1);
    a.check("insert into t values(4)", "inserted");
    a.check("commit", "ORA-08177");
    b.count(2);
    a.check("begin", "Begin");
    a.check("insert into t values(5)", "inserted");
    a.check("insert into t values(3)", "ORA-00001");
    a.check("commit", "ORA-");
    a.check("rollback", "Rollback");
    b.count(2);
    b.check(
        "create table child (id int, foreign key(id) references t(id))",
        "created",
    );
    b.check("insert into child values(1)", "inserted");
    b.check("delete from t where id=1", "ORA-02291");
    b.count(2);
    a.check("begin", "Begin");
    a.check("delete from t where id=3", "deleted");
    drop(a);
    b.count(2);
}

#[test]
fn promotion_rejoin_and_cold_recovery() {
    let dir = Cluster::new("promotion");
    let mut first = dir.start("0");
    let mut a = dir.primary("0", &mut first);
    let mut second = dir.start("1");
    a.check("create table t(id int primary key)", "created");
    a.check("begin", "Begin");
    a.check("insert into t values(1)", "inserted");
    a.check("insert into t values(2)", "inserted");
    a.check("commit", "Commit");
    a.check("create view vt as select id from t", "created");
    a.check("create sequence s start with 12", "created");
    a.check("select s.nextval from dual", "12");
    a.check("begin", "Begin");
    a.check("insert into t values(3)", "inserted");
    drop(first);
    let mut b = dir.primary("1", &mut second);
    b.count(2);
    b.check("select * from vt", "2 rows");
    b.check("select s.nextval from dual", "13");
    let mut first = dir.start("0");
    b.check("insert into t values(3)", "inserted");
    drop(second);
    dir.primary("0", &mut first).count(3);
    drop(first);
    let damaged = |id| {
        for entry in fs::read_dir(dir.0.join(format!("copy{id}"))).unwrap() {
            let path = entry.unwrap().path();
            if path
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("table-")
            {
                fs::write(path, b"damaged").unwrap();
            }
        }
    };
    damaged(0);
    let mut cold = dir.start("1");
    dir.primary("1", &mut cold).count(3);
    drop(cold);
    damaged(1);
    dir.rejected("0");
}

#[test]
fn kill_after_writing_both_replicas_before_publication() {
    use std::os::unix::fs::OpenOptionsExt;
    let dir = Cluster::new("interrupted-commit");
    let mut first = dir.start("0");
    let mut a = dir.primary("0", &mut first);
    a.check("create table t(id int primary key)", "created");
    a.check("insert into t values(1)", "inserted");
    let mut second = dir.start("1");
    // A FIFO at the staging path holds the writer in write(2) *after* both
    // replica directories have been synced. No fault hooks in the engine.
    let staging = dir.0.join("CURRENT.next");
    assert!(Command::new("mkfifo")
        .arg(&staging)
        .status()
        .unwrap()
        .success());
    let reader = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(&staging)
        .unwrap();
    // Opening the FIFO for reading lets open(2) return. Hold the writer by
    // using a full pipe so the short, atomic header write must block.
    let mut filler = fs::OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(&staging)
        .unwrap();
    while filler.write(&[0u8; 4096]).is_ok() {}
    writeln!(a.0, "insert into t values(2)").unwrap();
    let deadline = Instant::now() + Duration::from_secs(4);
    let proc = format!("/proc/{}/fd", first.0.id());
    let path = staging.canonicalize().unwrap();
    while !fs::read_dir(&proc)
        .unwrap()
        .flatten()
        .any(|fd| fs::read_link(fd.path()).ok().as_ref() == Some(&path))
    {
        assert!(
            Instant::now() < deadline,
            "writer did not reach CURRENT.next"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(first);
    drop((reader, filler));
    fs::remove_file(staging).unwrap();
    let mut b = dir.primary("1", &mut second);
    b.count(1);
    b.check("insert into t values(3)", "inserted");
    b.count(2);
    drop(second);
    fs::remove_file(dir.0.join("CURRENT")).unwrap();
    dir.rejected("0");
}

#[test]
fn transfers_and_savepoints() {
    let dir = Cluster::new("transfer");
    let mut first = dir.start("0");
    let mut a = dir.primary("0", &mut first);
    a.check(
        "create table acct(id int primary key, balance int check(balance >= 0))",
        "created",
    );
    a.check("insert into acct values(1,100),(2,100)", "inserted");
    a.check("create sequence seq start with 21", "created");
    a.check("begin", "Begin");
    a.check("update acct set balance=balance-50 where id=1", "updated");
    a.check("savepoint debit", "created");
    a.check("select seq.nextval from dual", "21");
    a.check("rollback to debit", "Rolled back");
    a.check("select seq.nextval from dual", "21");
    a.check("update acct set balance=balance+50 where id=2", "updated");
    a.check("commit", "Commit");
    a.check("begin", "Begin");
    a.check("update acct set balance=balance+100 where id=2", "updated");
    a.check(
        "update acct set balance=balance-100 where id=1",
        "ORA-02290",
    );
    a.check("rollback", "Rollback");
    drop(first);
    let mut second = dir.start("1");
    let mut b = dir.primary("1", &mut second);
    b.check("select seq.nextval from dual", "22");
    b.check("select balance from acct where id=1", "\n50.");
    b.check("select balance from acct where id=2", "\n150.");
}

#[test]
fn repeated_point_reads_follow_commits_and_keep_explicit_snapshots() {
    let dir = Cluster::new("resident-lookup");
    let mut member = dir.start("0");
    let mut a = dir.primary("0", &mut member);
    let mut b = Client::connect(&dir.0).unwrap();
    a.check("create table items(id int, qty int)", "created");
    let values = (1..=200)
        .map(|id| format!("({id},1)"))
        .collect::<Vec<_>>()
        .join(",");
    a.check(
        &format!("insert into items values {values}"),
        "200 rows inserted",
    );
    let lookup = "select qty from items where id=177";
    a.check(lookup, "\n1.000");
    a.check("begin", "Begin");
    b.check("update items set id=288 where id=177", "1 row updated");
    a.check(lookup, "\n1.000");
    a.check("commit", "Commit");
    a.check(lookup, "0 rows selected");
    b.check("insert into items values (177,3)", "inserted");
    a.check(lookup, "\n3.000");
    a.check("update items set qty=4 where id=177", "1 row updated");
    a.check(lookup, "\n4.000");
    b.check(lookup, "\n4.000");
}

#[test]
fn live_backup_restores_only_published_data_to_new_directory() {
    let dir = Cluster::new("backup-source");
    let copies = Cluster::new("backup-copies");
    let mut member = dir.start("0");
    let mut client = dir.primary("0", &mut member);
    client.check("create table t(id int primary key)", "created");
    client.check("insert into t values(1)", "inserted");
    client.check("create view vt as select id from t", "created");
    client.check("create sequence s start with 42", "created");
    client.check("select s.nextval from dual", "42");
    client.check("begin", "Begin");
    client.check("insert into t values(2)", "inserted");
    let backup = copies.0.join("backup");
    let restored = copies.0.join("restored");
    let copy = |mode: &str, src: &Path, dest: &Path| {
        Command::new(ORACLE)
            .arg(mode)
            .arg(src)
            .arg("--to")
            .arg(dest)
            .output()
            .unwrap()
    };
    let result = copy("--backup", &dir.0, &backup);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    client.check("commit", "Commit");
    client.count(2);
    assert!(!copy("--backup", &dir.0, &backup).status.success());
    assert!(!copy("--restore", &backup, &dir.0).status.success());
    client.count(2);
    drop(member);
    let damage = |replica| {
        for entry in fs::read_dir(backup.join(format!("copy{replica}"))).unwrap() {
            let entry = entry.unwrap();
            if entry.file_name().to_string_lossy().starts_with("table-") {
                fs::write(entry.path(), b"corrupt").unwrap();
            }
        }
    };
    damage(0);
    assert!(copy("--restore", &backup, &restored).status.success());
    damage(1);
    let failed = copies.0.join("incomplete");
    assert!(!copy("--restore", &backup, &failed).status.success());
    assert!(!failed.exists());
    let cluster = Cluster(restored);
    let mut recovered = cluster.start("1");
    let mut session = cluster.primary("1", &mut recovered);
    session.count(1);
    session.check("select * from vt", "1 rows");
    session.check("select s.nextval from dual", "43");
    session.check("insert into t values(1)", "ORA-00001");
    session.check("insert into t values(3)", "inserted");
    drop(recovered);
    let mut restarted = cluster.start("0");
    cluster.primary("0", &mut restarted).count(2);
}

#[test]
fn native_batch_publishes_once_and_rolls_back_every_table_on_error() {
    use std::process::Stdio;
    let dir = Cluster::new("batch-commit");
    let mut first = dir.start("0");
    let mut session = dir.primary("0", &mut first);
    session.check("create table a(id int primary key, v int)", "created");
    session.check("create table b(id int primary key, v int)", "created");
    session.check("status", "generation=3");
    let batch = |text: &str| {
        let mut command = Command::new(ORACLE)
            .arg("--connect")
            .arg(&dir.0)
            .args(["--batch-workers", "4"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        command
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        command.wait_with_output().unwrap()
    };
    let out=batch("insert into a values(1,7)\ninsert into b values(1,4)\nselect v from a where id=1\nselect v from b where id=1\n");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.find("7.000").unwrap() < text.find("4.000").unwrap());
    session.check("status", "generation=4");
    let failed = batch("update a set v=v-3 where id=1\ninsert into b values(1,8)\n");
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("ORA-00001"));
    session.check("status", "generation=4");
    let read = batch("select v from a where id=1\nselect v from b where id=1\n");
    assert!(read.status.success());
    session.check("status", "generation=4");
    session.check("begin", "Begin");
    let payload = "update a set v=v+10 where id=1\nupdate b set v=v-10 where id=1";
    session.check(
        &format!("@batch 2 {}\n{payload}", payload.len() + 1),
        "updated",
    );
    session.check("select v from a where id=1", "17.000");
    let mut other = Client::connect(&dir.0).unwrap();
    other.check("select v from a where id=1", "7.000");
    drop(first);
    let mut restarted = dir.start("1");
    let mut recovered = dir.primary("1", &mut restarted);
    recovered.check("status", "generation=4");
    recovered.check("select v from a where id=1", "7.000");
    recovered.check("select v from b where id=1", "4.000");
}

#[test]
fn session_and_worker_admission_preserve_active_transactions() {
    let dir = Cluster::new("admission");
    let mut primary = Member(
        Command::new(ORACLE)
            .arg("--ha")
            .arg(&dir.0)
            .args(["--member", "0"])
            .env("ORACLE_MAX_SESSIONS", "1")
            .env("ORACLE_BATCH_THREADS", "1")
            .env("ORACLE_IO_TIMEOUT_SECS", "1")
            .spawn()
            .unwrap(),
    );
    let mut session = dir.primary("0", &mut primary);
    session.check("create table t(id int)", "created");
    let mut extra = Client::connect(&dir.0).unwrap();
    let mut len = [0; 8];
    extra.0.read_exact(&mut len).unwrap();
    let size = u64::from_be_bytes(len);
    assert!(size < 1024);
    let mut message = vec![0; size as usize];
    extra.0.read_exact(&mut message).unwrap();
    assert!(message.starts_with(b"ORA-00018"));
    let stmt = "insert into t values (1)";
    let batch = |workers| format!("@batch {workers} {}\n{stmt}", stmt.len() + 1);
    session.check("BEGIN", "Begin");
    session.check("insert into t values (2)", "inserted");
    session.check(&batch(3), "ORA-00020");
    session.check("COMMIT", "ORA-02091");
    session.check("ROLLBACK", "Rollback");
    session.count(0);
    session.check(&batch(2), "inserted");
    session.check("BEGIN", "Begin");
    session.check("insert into t values (3)", "inserted");
    assert_eq!(session.0.read(&mut [0; 1]).unwrap(), 0);
    let mut after = dir.primary("0", &mut primary);
    after.count(1);
    after.check(&batch(2), "inserted");
    after.count(2);
}

#[test]
fn invalid_admission_limit_does_not_start_a_writer() {
    for (key, bad) in [
        ("ORACLE_MAX_SESSIONS", "0"),
        ("ORACLE_BATCH_THREADS", "-2"),
        ("ORACLE_IO_TIMEOUT_SECS", "never"),
        ("ORACLE_MAX_REPLY_BYTES", "0"),
        ("ORACLE_SHARED_REPLY_BYTES", "65535"),
        ("ORACLE_SHARED_REPLY_BYTES", "16777217"),
    ] {
        let dir = Cluster::new("invalid-admission");
        let mut member = Member(
            Command::new(ORACLE)
                .arg("--ha")
                .arg(&dir.0)
                .args(["--member", "0"])
                .env(key, bad)
                .spawn()
                .unwrap(),
        );
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(status) = member.0.try_wait().unwrap() {
                assert!(!status.success());
                break;
            }
            assert!(!dir.0.join("primary.sock").exists());
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
    }
}

#[test]
fn malformed_literals_abort_open_transactions_before_publication() {
    let dir = Cluster::new("bad-literal");
    let mut primary = dir.start("0");
    let mut client = dir.primary("0", &mut primary);
    client.check("create table t (id number, label varchar2(40))", "created");
    client.check("insert into t values(1e3,N'서울')", "inserted");
    let generation = client.sql("STATUS");
    for request in [
        "insert into t values (2.1.7,'bad')",
        "insert into t values (5,'bad)",
    ] {
        client.check("begin", "Begin");
        client.check("insert into t values(4,'pending')", "inserted");
        let payload = format!("insert into t values (1,'queued')\n{request}");
        let batch = format!("@batch 2 {}\n{payload}", payload.len() + 1);
        client.check(&batch, "ORA-017");
        client.check("commit", "ORA-02091");
        client.check("rollback", "Rollback");
        assert_eq!(client.sql("STATUS"), generation);
        client.count(1);
    }
    drop(primary);
    let mut revived = dir.start("0");
    let mut session = dir.primary("0", &mut revived);
    session.count(1);
    session.check("select * from t", "1000.000000000000000 | 서울");
}

#[test]
fn payload_update_checks_changed_keys_and_recovers_only_committed_rows() {
    let dir = Cluster::new("resident-keys");
    let mut primary = dir.start("0");
    let mut client = dir.primary("0", &mut primary);
    let input = (1..=1024)
        .map(|id| format!("({id},0)"))
        .collect::<Vec<_>>()
        .join(",");
    client.check("begin", "Begin");
    client.check(
        "create table t(id number primary key, qty number)",
        "created",
    );
    client.check(
        &format!("insert into t values {input}"),
        "1024 rows inserted",
    );
    client.check("commit", "Commit");
    let update = "update t set qty=qty+1 where qty>=0";
    client.check("begin", "Begin");
    client.check(update, "1024 rows updated");
    client.check("commit", "Commit");
    let query = "select id,qty from t where id>0 order by id";
    let committed = client.sql(query);
    assert_eq!(committed.lines().count(), 1026);
    for (index, line) in committed.lines().skip(2).enumerate() {
        assert_eq!(
            line,
            format!("{}.000000000000000 | 1.000000000000000", index + 1)
        );
    }

    client.check("begin", "Begin");
    client.check(update, "1024 rows updated");
    client.check("update t set id=2 where id=1", "ORA-00001");
    client.check("rollback", "Rollback");
    assert_eq!(client.sql(query), committed);
    client.check("begin", "Begin");
    client.check(update, "1024 rows updated");
    drop(primary);

    let mut restarted = dir.start("0");
    let mut recovered = dir.primary("0", &mut restarted);
    recovered.check("status", "generation=3");
    assert_eq!(recovered.sql(query), committed);
}

#[path = "benchmark/tpcc/commits.rs"]
mod commits;

// Force a real write that cannot be synchronized. Inactive slots contain
// disposable bytes and are never referenced by the committed manifest.
#[test]
fn failed_replica_sync_keeps_every_table_at_the_last_acknowledgement() {
    use std::os::unix::fs::OpenOptionsExt;
    let dir = Cluster::new("sync-failure");
    let mut primary = dir.start("0");
    let mut a = dir.primary("0", &mut primary);
    let tables = ["t", "u", "v", "w", "x", "y"];
    a.check("begin", "Begin");
    for table in tables {
        a.check(&format!("create table {table}(id int)"), "created");
        a.check(&format!("insert into {table} values(1)"), "inserted");
    }
    a.check("commit", "Commit");
    a.check("status", "generation=2");
    let manifest = fs::read(dir.0.join("CURRENT")).unwrap();
    let mut standby = dir.start("1");
    let inactive = dir.0.join("copy1/table-1.1");
    assert!(Command::new("mkfifo")
        .arg(&inactive)
        .status()
        .unwrap()
        .success());
    let mut pipe = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(&inactive)
        .unwrap();
    a.check("begin", "Begin");
    for table in tables {
        a.check(&format!("insert into {table} values(2)"), "inserted");
    }
    a.expect_failed_commit(&mut primary);
    assert!(pipe.read(&mut [0; 1024]).unwrap() > 0);
    drop(pipe);
    fs::remove_file(inactive).unwrap();
    assert_eq!(fs::read(dir.0.join("CURRENT")).unwrap(), manifest);
    let mut promoted = dir.primary("1", &mut standby);
    promoted.check("status", "generation=2");
    for table in tables {
        assert_eq!(
            promoted.sql(&format!("select id from {table}")),
            "1 rows selected.\nID\n1.000000000000000\n"
        );
    }
    // The first ten files were staged. Its failed sync must prevent
    // writing the next group, including the inactive catalog.
    assert!(dir.0.join("copy1/table-4.1").is_file());
    assert!(!dir.0.join("copy0/table-5.1").exists());
    promoted.check("begin", "Begin");
    for table in tables {
        promoted.check(&format!("insert into {table} values(3)"), "inserted");
    }
    promoted.check("commit", "Commit");
    drop(standby);
    let mut cold = dir.start("0");
    let mut client = dir.primary("0", &mut cold);
    client.check("status", "generation=3");
    for table in tables {
        assert_eq!(
            client.sql(&format!("select id from {table}")),
            "2 rows selected.\nID\n1.000000000000000\n3.000000000000000\n"
        );
    }
}

#[test]
fn limited_file_descriptors_preserve_large_publications() {
    // The smaller limit leaves one spare handle for a connected writer.
    // Even the pair of directory syncs must then be split.
    for limit in [14, 10] {
        check_descriptor_limit(limit);
    }
}

fn check_descriptor_limit(limit: usize) {
    let dir = Cluster::new("sync-descriptors");
    let mut primary = Member(
        Command::new("sh")
            .arg("-c")
            .arg(format!("ulimit -n {limit} && exec \"$@\""))
            .arg("limited")
            .arg(ORACLE)
            .arg("--ha")
            .arg(&dir.0)
            .args(["--member", "0"])
            .spawn()
            .unwrap(),
    );
    let mut a = dir.primary("0", &mut primary);
    a.check("begin", "Begin");
    for i in 0..12 {
        a.check(&format!("create table t{i}(id int)"), "created");
        a.check(&format!("insert into t{i} values({i})"), "inserted");
    }
    a.check("commit", "Commit");
    // First create the other slot, then publish with all names reusable.
    for _ in 0..2 {
        a.check("update t0 set id=id+1", "1 row updated");
    }
    drop(primary);
    let mut cold = dir.start("1");
    let mut b = dir.primary("1", &mut cold);
    b.check("status", "generation=4");
    for i in 0..12 {
        let expected = if i == 0 { 2 } else { i };
        assert_eq!(
            b.sql(&format!("select id from t{i}")),
            format!("1 rows selected.\nID\n{expected}.000000000000000\n")
        );
    }
}

#[path = "failover/publication.rs"]
mod publication;

#[path = "failover/replies.rs"]
mod replies;

#[path = "failover/writers.rs"]
mod writers;

#[path = "failover/appends.rs"]
mod appends;

#[path = "failover/local.rs"]
mod local;

#[test]
fn local_transaction_spellings_match_the_ha_session() {
    let dir = Cluster::new("transaction-start");
    let mut primary = dir.start("0");
    let mut client = dir.primary("0", &mut primary);
    client.check("create table t(id int)", "created");
    for start in [
        "begin; -- explicit",
        "Begin Transaction;;",
        "start /* comment */ transaction",
    ] {
        assert_eq!(client.sql(start), "Begin");
        client.check("insert into t values(1)", "inserted");
        client.check("begin", "ORA-01453");
        client.count(1);
        assert_eq!(client.sql("rollback"), "Rollback");
        client.count(0);
    }
}

#[test]
fn qualified_merge_recovers_only_committed_rows() {
    let dir = Cluster::new("merge-recovery");
    let mut primary = dir.start("0");
    let mut client = dir.primary("0", &mut primary);
    client.check("create table dest(k int primary key,v int not null)", "created");
    client.check("create table src(k int,delta int)", "created");
    client.check("insert into dest values(1,20),(2,10)", "2 rows inserted");
    client.check("insert into src values(1,5),(2,10),(3,15)", "3 rows inserted");
    let merge = "merge into dest d using src s on (d.k=s.k) \
                 when matched then update set d.v=d.v+s.delta \
                 when not matched then insert(k,v) values(s.k,s.delta)";
    let read = "select k,v from dest order by k";
    let original = client.sql(read);
    let generation = client.sql("status");
    for (column, error) in [("s.v", "ORA-00904"), ("d.missing", "ORA-00904"), ("d.v", "ORA-01400")] {
        client.check("begin", "Begin");
        client.check(merge, "2 rows updated; 1 row inserted");
        let bad = format!("merge into dest d using src s on (d.k=s.k) when matched then update set {column}=null");
        client.check(&bad, error);
        client.check("commit", "ORA-02091");
        client.check("rollback", "Rollback");
        assert_eq!(client.sql(read), original);
        assert_eq!(client.sql("status"), generation);
    }
    client.check("begin", "Begin");
    client.check(merge, "2 rows updated; 1 row inserted");
    client.check("commit", "Commit");
    let committed = client.sql(read);
    assert!(committed.contains("3 rows selected") && committed.contains("25.000"));
    let published = client.sql("status");
    assert_ne!(generation, published);
    client.check("begin", "Begin");
    client.check(merge, "3 rows updated");
    client.check(read, "30.000");
    drop(primary);
    let mut restarted = dir.start("0");
    let mut recovered = dir.primary("0", &mut restarted);
    assert_eq!(recovered.sql("status"), published);
    assert_eq!(recovered.sql(read), committed);
}

#[test]
fn derived_names_cannot_replace_a_table_in_a_committed_snapshot() {
    let dir = Cluster::new("derived-recovery");
    let mut primary = dir.start("0");
    let mut client = dir.primary("0", &mut primary);
    client.check(
        "create table accounts(id int primary key,balance int)",
        "created",
    );
    client.check("insert into accounts values(1,100)", "1 row inserted");
    client.check("create table audit(id int)", "created");
    let original = client.sql("select * from accounts");
    let generation = client.sql("status");
    client.check("begin", "Begin");
    client.check(
        "with accounts as (select 7 as id,42 as balance from dual) select * from accounts",
        "42.000000000000000",
    );
    client.check("insert into audit values(7)", "1 row inserted");
    client.check("commit", "Commit");
    let published = client.sql("status");
    assert_ne!(generation, published);
    drop(primary);
    let mut restarted = dir.start("0");
    let mut recovered = dir.primary("0", &mut restarted);
    assert_eq!(recovered.sql("status"), published);
    recovered.check("select * from audit", "7.000000000000000");
    assert_eq!(recovered.sql("select * from accounts"), original);
}

#[test]
fn unknown_destination_never_advances_the_generation() {
    let dir = Cluster::new("unknown-destination");
    let mut primary = dir.start("0");
    let mut client = dir.primary("0", &mut primary);
    for table in ["a", "b"] {
        client.check(
            &format!("create table {table}(id int primary key, v int)"),
            "created",
        );
        client.check(&format!("insert into {table} values(1,5)"), "inserted");
    }
    let generation = client.sql("status");
    for workers in [1, 2] {
        let data = "update a set v=v+1 where id=1\nupdate b set v=9,ghost=7 where id=1";
        let request = format!("@batch {workers} {}\n{data}", data.len() + 1);
        client.check(&request, "ORA-00904");
        assert_eq!(client.sql("status"), generation);
    }
    client.check("begin", "Begin");
    client.check("update a set v=55", "1 row updated");
    client.check("insert into b(id,ghost) values(2,9)", "ORA-00904");
    client.check("commit", "ORA-02091");
    client.check("rollback", "Rollback");
    assert_eq!(client.sql("status"), generation);
    drop(primary);
    let mut restarted = dir.start("0");
    let mut recovered = dir.primary("0", &mut restarted);
    assert_eq!(recovered.sql("status"), generation);
    for table in ["a", "b"] {
        let rows = recovered.sql(&format!("select v from {table}"));
        assert_eq!(rows.trim(), "1 rows selected.\nV\n5.000000000000000");
    }
}

#[test]
fn stored_cursor_updates_recover_only_committed_work() {
    const ADVANCE: &str = "begin advance(); end;";
    const ROWS: &str = "select state from tasks order by id";
    const COMMITTED: &str = "3 rows selected.\nSTATE\ndone\nopen\nopen";
    const PENDING: &str = "3 rows selected.\nSTATE\ndone\ndone\nopen";
    let dir = Cluster::new("cursor-recovery");
    let mut primary = dir.start("0");
    let mut client = dir.primary("0", &mut primary);
    client.check(
        "create table tasks(id int primary key, state varchar2(10))",
        "created",
    );
    client.check(
        "insert into tasks values(3,'open'),(2,'open'),(1,'open')",
        "3 rows inserted",
    );
    client.check(
        concat!(
            "create or replace procedure advance is cursor q is ",
            "select id from tasks where state='open' order by id fetch first 1 rows only; ",
            "target_id number; begin open q; fetch q into target_id; ",
            "if q%found then update tasks set state='done' where id=target_id; ",
            "end if; close q; end;"
        ),
        "Procedure created",
    );
    client.check("begin", "Begin");
    client.check(ADVANCE, "successfully completed");
    client.check("commit", "Commit");
    let generation = client.sql("status");
    assert_eq!(client.sql(ROWS).trim(), COMMITTED);
    client.check("begin", "Begin");
    client.check(ADVANCE, "successfully completed");
    assert_eq!(client.sql(ROWS).trim(), PENDING);
    drop(primary);

    let mut restarted = dir.start("0");
    let mut recovered = dir.primary("0", &mut restarted);
    assert_eq!(recovered.sql("status"), generation);
    assert_eq!(recovered.sql(ROWS).trim(), COMMITTED);
    recovered.check("begin", "Begin");
    recovered.check(ADVANCE, "successfully completed");
    assert_eq!(recovered.sql(ROWS).trim(), PENDING);
    recovered.check("rollback", "Rollback");
    assert_eq!(recovered.sql(ROWS).trim(), COMMITTED);
    assert_eq!(recovered.sql("status"), generation);
}

#[test]
fn parent_references_are_checked_at_ha_publication_and_after_restart() {
    let dir = Cluster::new("parent-reference");
    let mut first = dir.start("0");
    let mut writer = dir.primary("0", &mut first);
    writer.check("create table p(id int primary key)", "created");
    writer.check("create table c(pid int references p(id))", "created");
    writer.check("insert into p values(5)", "inserted");
    writer.check("insert into c values(5)", "inserted");
    let original = writer.sql("STATUS");
    writer.check("begin", "Begin");
    writer.check("update p set id=9", "1 row updated");
    writer.check("commit", "ORA-02291");
    assert_eq!(writer.sql("STATUS"), original);
    writer.check("begin", "Begin");
    writer.check("update p set id=9", "1 row updated");
    writer.check("update c set pid=9", "1 row updated");
    writer.check("commit", "Commit");
    drop(first);
    let mut restarted = dir.start("0");
    let mut reader = dir.primary("0", &mut restarted);
    reader.check("alter table c rename column pid to lost", "ORA-02291");
    reader.check("delete from p", "ORA-02291");
    reader.check("select id from p", "9.000000000000000");
    reader.check("select pid from c", "9.000000000000000");
}
