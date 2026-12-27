//! Count UTF-8 payload bytes including the separators between batch replies.
use super::*;

const LIMIT: usize = 64;
const TOO_LARGE: &str = "ORA-04030: SQL reply byte limit exceeded";

fn batch(sql: &str) -> String {
    format!("@batch 2 {}\n{sql}", sql.len() + 1)
}

#[test]
fn reply_limit_is_checked_before_publication_and_rollback() {
    let dir = Cluster::new("reply-limit");
    let mut writer = Member(
        Command::new(ORACLE)
            .arg("--ha")
            .arg(&dir.0)
            .args(["--member", "0"])
            .env("ORACLE_MAX_REPLY_BYTES", LIMIT.to_string())
            .spawn()
            .unwrap(),
    );
    let mut client = dir.primary("0", &mut writer);
    client.check("create table t(id number, v varchar2(100))", "created");
    client.check("create table u(id number)", "created");
    let exact = "é".repeat(22);
    let reply = format!("1 rows selected.\nV\n{exact}\n");
    assert_eq!(reply.len(), LIMIT);
    let insert = format!("insert into t values(1,'{exact}'),(2,'{exact}a')");
    client.check(&insert, "2 rows inserted");
    let status = client.sql("STATUS");
    for query in ["select v from t where id=1", "select v from t where id=2"] {
        for command in [query.to_owned(), batch(query)] {
            let expected = if query.ends_with('1') {
                &reply
            } else {
                TOO_LARGE
            };
            assert_eq!(client.sql(&command), expected);
        }
    }
    client.check("select v from t", TOO_LARGE);
    assert_eq!(client.sql(&format!("values ('{exact}')")), TOO_LARGE);
    // DDL uses a custom reply instead of the row formatter. The final
    // transaction guard must still prevent publication.
    let table = "a".repeat(55);
    assert_eq!(
        client.sql(&format!("create table {table}(id int)")),
        TOO_LARGE
    );
    client.check(&format!("select * from {table}"), "ORA-00942");
    assert_eq!(client.sql("STATUS"), status);
    let over = format!("insert into t values(3,'{exact}123456') returning v");
    assert_eq!(client.sql(&over), TOO_LARGE);
    client.count(2);
    assert_eq!(client.sql("STATUS"), status);
    client.check("begin", "Begin");
    client.check("insert into u values(1)", "inserted");
    assert_eq!(client.sql("select v from t where id=2"), TOO_LARGE);
    client.check("commit", "ORA-02091");
    client.check("rollback", "Rollback");
    client.check("select count(*) from u", "COUNT(*)\n0");
    assert_eq!(client.sql("STATUS"), status);

    // Both individual replies fit. The separating newline alone overflows.
    let one = "1 row inserted";
    let slots = LIMIT - one.len() - "1 rows selected.\nV\n\n".len();
    for (id, n) in [(3, slots), (4, slots - 1)] {
        client.check(
            &format!("insert into t values({id},'{}')", "x".repeat(n)),
            "inserted",
        );
    }
    let before = client.sql("STATUS");
    let pair = |id| {
        batch(&format!(
            "insert into u values(9)\nselect v from t where id={id}"
        ))
    };
    assert_eq!(client.sql(&pair(3)), TOO_LARGE);
    assert_eq!(client.sql("STATUS"), before);
    client.check("select count(*) from u", "COUNT(*)\n0");
    let expected = format!("{one}\n1 rows selected.\nV\n{}\n", "x".repeat(slots - 1));
    assert_eq!(expected.len(), LIMIT);
    assert_eq!(client.sql(&pair(4)), expected);
    let committed = client.sql("STATUS");
    drop(writer);
    let mut cold = dir.start("1");
    let mut recovered = dir.primary("1", &mut cold);
    assert_eq!(
        recovered.sql("STATUS"),
        committed.replace("member=0", "member=1")
    );
    recovered.count(4);
    recovered.check("select count(*) from u", "COUNT(*)\n1");
}

#[test]
fn pipelined_batches_keep_exact_boundaries_and_reject_invalid_utf8() {
    let dir = Cluster::new("batch-input");
    let mut writer = dir.start("0");
    let mut client = dir.primary("0", &mut writer);
    client.check("create table t(id int, v varchar2(100))", "created");
    client.check("insert into t values(1,'서울')", "1 row inserted");
    let status = client.sql("STATUS");
    let query = "select v from t where id=1";
    let expected = "1 rows selected.\nV\n서울\n";
    // Interleave frames that fit the reader with frames larger than it.
    for padding in [0, 8191, 8192, 16384, 1] {
        let padded = batch(&format!("{}{query}", " ".repeat(padding)));
        let input = format!("{padded}\n{}\nSTATUS\n", batch(query));
        client.0.write_all(input.as_bytes()).unwrap();
        assert_eq!(client.receive(), expected);
        assert_eq!(client.receive(), expected);
        assert_eq!(client.receive(), status);
    }
    client.0.write_all(b"@batch 1 0\nSTATUS\n").unwrap();
    assert!(client.receive().starts_with("ORA-00096"));
    assert_eq!(client.receive(), status);

    for padding in [0, 16384] {
        let mut bad = Client::connect(&dir.0).unwrap();
        let mut body = b"update t set v='lost' where id=1\n".to_vec();
        body.resize(body.len() + padding, b' ');
        body.push(0xff);
        writeln!(bad.0, "@batch 1 {}", body.len()).unwrap();
        bad.0.write_all(&body).unwrap();
        bad.0.shutdown(std::net::Shutdown::Write).unwrap();
        assert_eq!(bad.0.read(&mut [0]).unwrap(), 0);
        assert_eq!(client.sql("STATUS"), status);
        assert_eq!(client.sql(&batch(query)), expected);
    }
}

fn mapped_cli(dir: &Cluster, sql: &str, batch: bool) -> std::process::Output {
    use std::process::Stdio;
    let mut command = Command::new(ORACLE);
    command.arg("--connect").arg(&dir.0).arg("--shared-replies");
    if batch {
        command.args(["--batch-workers", "1"]);
    }
    let mut child = command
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
    child.wait_with_output().unwrap()
}

#[test]
fn shared_replies_require_negotiation_before_sql() {
    let dir = Cluster::new("shared-off");
    let mut writer = dir.start("0");
    let mut normal = dir.primary("0", &mut writer);
    let before = normal.sql("STATUS");
    let result = mapped_cli(&dir, "create table forbidden(id int)\n", false);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("shared replies unavailable"));
    assert_eq!(normal.sql("STATUS"), before);
    normal.check("select * from forbidden", "ORA-00942");
}

fn message_fixture(dir: &Cluster, capacity: usize, count: usize) -> (Member, Client, String) {
    let mut writer = Member(
        Command::new(ORACLE)
            .arg("--ha")
            .arg(&dir.0)
            .args(["--member", "0"])
            .env("ORACLE_SHARED_REPLY_BYTES", capacity.to_string())
            .spawn()
            .unwrap(),
    );
    let mut client = dir.primary("0", &mut writer);
    client.check(
        "create table msg(id int primary key, v varchar2(4000))",
        "created",
    );
    let text = "서울".repeat(500);
    let rows = (0..count)
        .map(|i| format!("({i},'{text}')"))
        .collect::<Vec<_>>()
        .join(",");
    client.check(
        &format!("insert into msg values{rows}"),
        &format!("{count} rows inserted"),
    );
    (writer, client, text)
}

#[test]
fn mapped_and_inline_cli_results_match_across_reuse_and_rollback() {
    let dir = Cluster::new("shared-cli");
    let (_writer, mut client, text) = message_fixture(&dir, 128 * 1024, 48);
    let short = "select v from msg where id=0";
    let large = "select v from msg where id<32";
    let over = "select v from msg where id>=0";
    let mut sql = String::new();
    let mut expected = String::new();
    for query in [short, large, over, large, short] {
        sql.push_str(query);
        sql.push('\n');
        expected.push_str(&client.sql(query));
        expected.push('\n');
    }
    assert!(client.sql(large).len() > 65536);
    assert!(client.sql(over).len() > 131072);
    let output = mapped_cli(&dir, &sql, false);
    assert!(output.status.success(), "{:?}", output.stderr);
    assert_eq!(output.stdout, expected.as_bytes());
    let body = format!("{large}\n{short}\n");
    let output = mapped_cli(&dir, &body, true);
    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        format!("{}\n{}\n", client.sql(large), client.sql(short)).as_bytes()
    );
    let failed = mapped_cli(
        &dir,
        &format!("{large}\nupdate msg set v='lost' where id=0\ninsert into msg values(0,'bad')\n"),
        true,
    );
    assert!(!failed.status.success());
    assert!(failed.stdout.is_empty());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("ORA-00001"));
    assert_eq!(client.sql(short), format!("1 rows selected.\nV\n{text}\n"));
}

// Read only the handoff marker. Linux discards the attached descriptor
// when read(2) has no control buffer. Intentionally withhold consumption.
fn pending_client(dir: &Cluster) -> Client {
    let mut client = Client::connect(&dir.0).unwrap();
    client.0.write_all(b"@shm 1\n").unwrap();
    let mut marker = [0];
    client.0.read_exact(&mut marker).unwrap();
    assert_eq!(marker, *b"M");
    client
}

fn pending_reply(client: &mut Client, request: &str) {
    client.0.write_all(request.as_bytes()).unwrap();
    let mut header = [0; 8];
    client.0.read_exact(&mut header).unwrap();
    let length = u64::from_be_bytes(header);
    let tag = 1u64 << 63;
    assert!((tag + 65536..=tag + 131072).contains(&length));
}

#[test]
fn pending_mapped_reply_does_not_decide_commit_or_rollback() {
    let dir = Cluster::new("mapped-ack");
    let mut writer = Member(
        Command::new(ORACLE)
            .arg("--ha")
            .arg(&dir.0)
            .args(["--member", "0"])
            .env("ORACLE_SHARED_REPLY_BYTES", "131072")
            .env("ORACLE_IO_TIMEOUT_SECS", "1")
            .spawn()
            .unwrap(),
    );
    let mut ordinary = dir.primary("0", &mut writer);
    ordinary.check(
        "create table t(id int primary key, v varchar2(4000))",
        "created",
    );
    let payload = "a".repeat(3000);
    ordinary.check(
        &format!("insert into t values(0,'{payload}')"),
        "1 row inserted",
    );
    let select = "select v from t where id=0\n".repeat(24);
    let request = |body: &str| format!("@batch 1 {}\n{body}", body.len());
    for invalid in [true, false] {
        let mut stalled = pending_client(&dir);
        stalled.check("begin", "Begin");
        stalled.check("insert into t values(1,'private')", "1 row inserted");
        pending_reply(&mut stalled, &request(&select));
        ordinary.count(1);
        if invalid {
            stalled.0.write_all(b"!commit\n").unwrap();
        }
        assert_eq!(stalled.0.read(&mut [0]).unwrap(), 0);
        // The observer has the same idle timeout as the blocked session.
        ordinary = Client::connect(&dir.0).unwrap();
        ordinary.count(1);
    }
    let mut client = pending_client(&dir);
    let write = format!("insert into t values(1,'durable')\n{select}");
    pending_reply(&mut client, &request(&write));
    drop(writer);
    let mut cold = dir.start("1");
    let mut recovered = dir.primary("1", &mut cold);
    recovered.count(2);
    recovered.check("select v from t where id=1", "durable");
}

#[test]
fn borrowed_shared_replies_survive_switching_paths_and_server_exit() {
    use oracle_rust::ha::{SharedClient, SharedReply};
    const CAPACITY: usize = 128 * 1024;
    let dir = Cluster::new("shared-client");
    let (writer, mut control, _) = message_fixture(&dir, CAPACITY, 48);

    // SAFETY: the fixture owns the server and its private directory.
    let connect =
        |limit| unsafe { SharedClient::connect(&dir.0, limit, Duration::from_secs(5)).unwrap() };
    let mut session = connect(2 * CAPACITY);
    for invalid in ["status\ncommit", "@batch 1 1", "@shm 1"] {
        assert!(session.query(invalid, |_| panic!()).is_err());
    }
    let mut slot = None;
    for (count, batch) in [(1, false), (32, false), (48, false), (34, true), (32, true)] {
        let sql = format!("select v from msg where id<{count}");
        let expected = control.sql(&sql);
        let check = |reply: SharedReply<'_>| {
            assert_eq!(reply.bytes(), expected.as_bytes());
            let mapped = matches!(reply, SharedReply::Mapped(_));
            assert_eq!(mapped, matches!(count, 32 | 34));
            if mapped {
                let address = reply.bytes().as_ptr() as usize;
                assert_eq!(*slot.get_or_insert(address), address);
            }
        };
        if batch {
            session.batch(2, &sql, check).unwrap();
        } else {
            session.query(&sql, check).unwrap();
        }
    }
    let query = "select v from msg where id<32";
    let mut small = connect(32);
    assert_eq!(
        small.query(query, |r| r.bytes().len()).unwrap(),
        control.sql(query).len()
    );
    assert!(small.query("select v from msg", |_| panic!()).is_err());
    assert!(small.query("status", |_| panic!()).is_err());
    session
        .query("select * from missing", |r| {
            assert!(matches!(r, SharedReply::Inline(_)));
            assert!(r.bytes().starts_with(b"ORA-"));
        })
        .unwrap();
    session
        .query("begin", |r| assert_eq!(r.bytes(), b"Begin"))
        .unwrap();
    session
        .query("delete from msg where id=47", |r| {
            assert!(!r.bytes().starts_with(b"ORA-"));
        })
        .unwrap();
    let expected = control.sql(query);
    let mut observed = false;
    let result = session.query(query, |reply| {
        drop(writer);
        assert_eq!(reply.bytes(), expected.as_bytes());
        observed = true;
    });
    assert!(observed && result.is_err());
    assert!(session.query("commit", |_| panic!()).is_err());
    let mut cold = dir.start("0");
    let mut recovered = dir.primary("0", &mut cold);
    recovered.check("select count(*) from msg", "COUNT(*)\n48");
}

/// Compare warm local sessions. Include query processing and every reply
/// byte, exclude connection setup, DDL, preparation of expected results
/// and client buffer allocation. Each connection gets the same SQL.
#[test]
#[ignore = "timing comparison on a dedicated machine"]
fn compare_shared_client_with_reused_socket_buffer() {
    use oracle_rust::ha::{SharedClient, SharedReply};

    const SLOT: usize = 2 * 1024 * 1024;
    let dir = Cluster::new("shared-client-timing");
    let (_writer, mut plain, _) = message_fixture(&dir, SLOT, 512);
    // SAFETY: our private test server owns the only writable mapping.
    let mut shared =
        unsafe { SharedClient::connect(&dir.0, SLOT, Duration::from_secs(5)).unwrap() };
    plain
        .0
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    for (rows, repeats) in [(1, 128), (32, 64), (128, 24), (512, 12)] {
        let sql = format!("select v from msg where id<{rows}");
        let request = format!("{sql}\n");
        let expected = plain.sql(&sql);
        let mut buffer = vec![0; expected.len()];
        let mut time_queries = |use_slot: bool, iterations: usize| {
            let start = Instant::now();
            for _ in 0..iterations {
                if use_slot {
                    shared
                        .query(&sql, |reply| {
                            assert_eq!(matches!(reply, SharedReply::Mapped(_)), rows > 1);
                            assert_eq!(reply.bytes(), expected.as_bytes());
                        })
                        .unwrap();
                } else {
                    plain.0.write_all(request.as_bytes()).unwrap();
                    let mut header = [0; 8];
                    plain.0.read_exact(&mut header).unwrap();
                    assert_eq!(u64::from_be_bytes(header), buffer.len() as u64);
                    plain.0.read_exact(&mut buffer).unwrap();
                    assert_eq!(buffer, expected.as_bytes());
                }
            }
            start.elapsed().as_nanos() / iterations as u128
        };
        time_queries(false, 3);
        time_queries(true, 3);
        for pair in 0..16 {
            let first = pair % 2;
            let mut timings = [0; 2];
            for index in [first, 1 - first] {
                timings[index] = time_queries(index == 1, repeats);
            }
            println!(
                "bytes={} pair={pair} socket_ns={} shared_ns={}",
                expected.len(),
                timings[0],
                timings[1]
            );
        }
    }
}
