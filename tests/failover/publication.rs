//! Inject errors only into the disposable writer. Each test starts from a
//! previously committed database so initialization cannot consume a fault.
use super::*;

#[test]
#[ignore = "requires Linux strace syscall fault injection"]
fn publication_boundaries() {
    // strace counts calls per thread. The session syncs one file itself,
    // then the replica directories, temporary manifest and root. Verify the
    // actual target as well so a change to this sequence fails the test.
    for (fault, target, published) in [
        ("fsync:error=EIO:when=2", "copy0", false),
        ("fsync:error=EIO:when=3", "copy1", false),
        ("fsync:error=EIO:when=4", "CURRENT.next", false),
        ("rename:error=EIO:when=1", "CURRENT", false),
        ("fsync:error=EIO:when=5", ".", true),
    ] {
        exercise(fault, target, published);
    }
}

fn exercise(fault: &str, target: &str, published: bool) {
    let dir = Cluster::new("publication-fault");
    {
        let mut initial = dir.start("0");
        let mut client = dir.primary("0", &mut initial);
        client.check("begin", "Begin");
        for table in ["t", "u"] {
            client.check(
                &format!("create table {table}(id int primary key,v int)"),
                "created",
            );
            client.check(&format!("insert into {table} values(1,5)"), "inserted");
        }
        appends::seed(&mut client, "events");
        client.check("commit", "Commit");
    }
    let marker = dir.0.join("CURRENT");
    let previous = fs::read(&marker).unwrap();
    let root = dir.0.canonicalize().unwrap();
    let mut writer = traced_writer(&root, fault);
    let mut client = dir.primary("0", &mut writer);
    let mut standby = dir.standby_at(2);
    client.check("begin", "Begin");
    client.check("update t set v=7", "1 row updated");
    client.check("update u set v=9", "1 row updated");
    client.check("insert into events values(2,'new')", "inserted");
    client.expect_failed_commit(&mut writer);
    verify_fault(&root, target);
    assert!(root.join("copy0/append-2.0").exists());
    assert_eq!(fs::read(&marker).unwrap() != previous, published);

    let generation = if published { 3 } else { 2 };
    let mut promoted = dir.primary("1", &mut standby);
    assert_eq!(
        promoted.sql("status"),
        format!("PRIMARY member=1 generation={generation}")
    );
    let (t, u) = if published { (7, 9) } else { (5, 5) };
    check_values(&mut promoted, t, u);
    let event_count = if published { 2 } else { 1 };
    let events = format!("1 rows selected.\nCOUNT(*)\n{event_count}\n");
    assert_eq!(promoted.sql("select count(*) from events"), events);
    promoted.check("update t set v=v+1", "1 row updated");
    drop(standby);
    let mut cold = dir.start("0");
    let mut client = dir.primary("0", &mut cold);
    assert_eq!(
        client.sql("status"),
        format!("PRIMARY member=0 generation={}", generation + 1)
    );
    check_values(&mut client, t + 1, u);
    assert_eq!(client.sql("select count(*) from events"), events);
    println!(
        "PASS fault={target} no reply, promoted generation={generation}, cold generation={}",
        generation + 1
    );
}

fn check_values(client: &mut Client, t: u32, u: u32) {
    for (table, value) in [("t", t), ("u", u)] {
        assert_eq!(
            client.sql(&format!("select v from {table}")),
            format!("1 rows selected.\nV\n{value}.000000000000000\n")
        );
    }
}

// -D keeps the database process as our child so Member can always reap it.
fn traced_writer(root: &Path, fault: &str) -> Member {
    Member(
        Command::new("strace")
            .args([
                "-D",
                "-ff",
                "-y",
                "-qq",
                "-s",
                "4096",
                "-e",
                "trace=fsync,rename",
                "-e",
            ])
            .arg(format!("inject={fault}"))
            .arg("-o")
            .arg(root.join("trace"))
            .arg(ORACLE)
            .arg("--ha")
            .arg(root)
            .args(["--member", "0"])
            .spawn()
            .unwrap(),
    )
}

fn verify_fault(root: &Path, target: &str) {
    let mut failures = Vec::new();
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name().as_encoded_bytes().starts_with(b"trace.") {
            let text = fs::read_to_string(entry.path()).unwrap();
            failures.extend(
                text.lines()
                    .filter(|line| line.contains("INJECTED"))
                    .map(str::to_owned),
            );
        }
    }
    assert_eq!(failures.len(), 1, "{failures:?}");
    let (call, result) = failures[0].split_once(" = -1 EIO ").expect("missing EIO");
    assert!(result.contains("INJECTED"));
    if target == "CURRENT" {
        assert_eq!(
            call,
            format!(
                "rename({:?}, {:?})",
                root.join("CURRENT.next"),
                root.join("CURRENT")
            )
        );
    } else {
        let path = if target == "." {
            root.to_owned()
        } else {
            root.join(target)
        };
        assert!(
            call.starts_with("fsync(") && call.ends_with(&format!("<{}>)", path.display())),
            "wrong sync target for {target}: {call}"
        );
    }
}
