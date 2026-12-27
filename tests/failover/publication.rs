//! Inject errors only into the disposable writer. Each test starts from a
//! previously committed database so initialization cannot consume a fault.
use super::*;

#[test]
#[ignore = "requires Linux strace syscall fault injection"]
fn publication_boundaries() {
    // A worker's first fsync may target either a data file or directory.
    // Filter by path before injecting, and verify the actual syscall below.
    for (operation, target, published) in [
        ("fsync", "copy0", false),
        ("fsync", "copy1", false),
        ("write", "CURRENT.next", false),
        ("fsync", "CURRENT.next", false),
        ("rename", "CURRENT.next", false),
        ("fsync", ".", true),
    ] {
        exercise(operation, target, published);
    }
    check_directory_overlap();
    check_reused_manifest(false);
    check_reused_manifest(true);
}

fn exercise(operation: &str, target: &str, published: bool) {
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
    let fault = format!("{operation}:error=EIO:when=1");
    let mut writer = traced_writer(&root, &fault, &[target]);
    let mut client = dir.primary("0", &mut writer);
    let mut standby = dir.standby_at(2);
    client.check("begin", "Begin");
    client.check("update t set v=7", "1 row updated");
    client.check("update u set v=9", "1 row updated");
    client.check("insert into events values(2,'new')", "inserted");
    client.expect_failed_commit(&mut writer);
    verify_fault(&root, operation, target);
    if matches!(target, "copy0" | "copy1") {
        assert!(!root.join("CURRENT.next").exists());
    }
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
        "PASS fault={operation} on {target} no reply, promoted generation={generation}, cold generation={}",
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

fn target_path(root: &Path, target: &str) -> PathBuf {
    if target == "." {
        root.to_owned()
    } else {
        root.join(target)
    }
}

// -D keeps the database process as our child so Member can always reap it.
fn traced_writer(root: &Path, fault: &str, targets: &[&str]) -> Member {
    let mut command = Command::new("strace");
    command.args([
        "-D",
        "-f",
        "-y",
        "-qq",
        "-s",
        "4096",
        "-e",
        "trace=write,fsync,rename",
        "-e",
    ]);
    command.arg(format!("inject={fault}"));
    for target in targets {
        command.arg("-P").arg(target_path(root, target));
    }
    Member(
        command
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

fn verify_fault(root: &Path, operation: &str, target: &str) {
    let trace = fs::read_to_string(root.join("trace")).unwrap();
    let mut failures = trace.lines().filter(|line| line.contains("INJECTED"));
    let failure = failures.next().expect("missing fault");
    assert!(failures.next().is_none(), "{trace}");
    let (call, _) = failure.split_once(" = -1 EIO ").expect("missing EIO");
    if operation == "rename" {
        assert!(
            call.ends_with(&format!(
                "rename({:?}, {:?})",
                root.join("CURRENT.next"),
                root.join("CURRENT")
            )),
            "{call}"
        );
    } else {
        let path = target_path(root, target);
        let args = call
            .split_once(&format!("{operation}("))
            .expect("wrong syscall")
            .1;
        assert_eq!(
            args.split_once('<').unwrap().1.split_once('>').unwrap().0,
            path.to_str().unwrap(),
            "{call}"
        );
    }
}

fn check_directory_overlap() {
    let dir = Cluster::new("directory-overlap");
    {
        let mut initial = dir.start("0");
        let mut client = dir.primary("0", &mut initial);
        client.check("create table t(id int)", "created");
        client.check("insert into t values (1)", "1 row inserted");
    }
    let root = dir.0.canonicalize().unwrap();
    let mut writer = traced_writer(
        &root,
        "fsync:delay_enter=250ms",
        &["copy0", "copy1", "CURRENT.next"],
    );
    let mut client = dir.primary("0", &mut writer);
    let mut offset = 0;
    for id in 2..=4 {
        if id == 4 {
            // Only replica 1 lost its inactive slot. This write must
            // establish the recreated directory entry before publication.
            fs::rename(root.join("copy1/table-0.0"), root.join("saved-slot")).unwrap();
        }
        client.check(&format!("insert into t values ({id})"), "1 row inserted");
        client.count(id);
        let trace = fs::read_to_string(root.join("trace")).unwrap();
        check_directory_trace(&trace[offset..], id != 3);
        offset = trace.len();
    }
    drop(writer);
    let mut cold = dir.start("0");
    dir.primary("0", &mut cold).count(4);
    println!("PASS concurrent directory syncs after restart and recreation, reuse between them");
}

fn check_directory_trace(trace: &str, expect_sync: bool) {
    let (before, write) = trace.split_once("write(").expect("missing manifest write");
    assert!(
        write.lines().next().unwrap().contains("/CURRENT.next>"),
        "{trace}"
    );
    if !expect_sync {
        assert!(
            !before.contains("fsync("),
            "unexpected directory sync on reuse: {trace}"
        );
        return;
    }
    // The merged trace marks a call unfinished if another thread enters
    // before it returns. Delayed entry makes this overlap observable.
    for replica in ["copy0", "copy1"] {
        assert!(before.contains(&format!("/{replica}>")), "{trace}");
    }
    assert_eq!(before.matches("fsync(").count(), 2, "{trace}");
    assert!(before.contains("<unfinished ...>"), "{trace}");
    assert!(before.contains("<... fsync resumed>"), "{trace}");
    assert_eq!(before.matches("(DELAYED)").count(), 2, "{trace}");
}

// Four changed tables and the catalog fill one ten-file replica group.
fn stage_four(client: &mut Client, id: usize) {
    client.check("begin", "Begin");
    for table in ["t", "u", "v", "w"] {
        if id == 1 {
            client.check(&format!("create table {table}(id int)"), "created");
        }
        client.check(&format!("insert into {table} values({id})"), "inserted");
    }
}

fn check_reused_manifest(fail_replica: bool) {
    const SLOT: &str = "copy0/table-0.1";
    let dir = Cluster::new("manifest-group");
    {
        let mut initial = dir.start("0");
        let mut client = dir.primary("0", &mut initial);
        for id in 1..=2 {
            stage_four(&mut client, id);
            client.check("commit", "Commit");
        }
    }
    let root = dir.0.canonicalize().unwrap();
    let mut writer = if fail_replica {
        traced_writer(&root, "fsync:error=EIO:when=1", &[SLOT])
    } else {
        traced_writer(&root, "fsync:delay_enter=250ms", &[SLOT, "CURRENT.next"])
    };
    let mut client = dir.primary("0", &mut writer);
    // Establish both directories after election. Slot 1 is next.
    stage_four(&mut client, 3);
    client.check("commit", "Commit");
    let marker = root.join("CURRENT");
    let previous = fs::read(&marker).unwrap();
    let trace = root.join("trace");
    let offset = fs::metadata(&trace).unwrap().len() as usize;
    let mut standby = dir.standby_at(4);
    stage_four(&mut client, 4);
    if fail_replica {
        client.expect_failed_commit(&mut writer);
        verify_fault(&root, "fsync", SLOT);
        assert_eq!(fs::read(&marker).unwrap(), previous);
        assert!(!fs::read(root.join("CURRENT.next")).unwrap().is_empty());
    } else {
        client.check("commit", "Commit");
        let calls = fs::read_to_string(&trace).unwrap();
        let (before, _) = calls[offset..]
            .split_once("rename(")
            .expect("missing rename");
        assert_eq!(before.matches("fsync(").count(), 2, "{before}");
        assert!(before.contains("/copy0/table-0.1>") && before.contains("/CURRENT.next>"));
        let second = before.rfind("fsync(").unwrap();
        assert_eq!(
            before[second..].matches("(DELAYED)").count(),
            2,
            "expected both syncs in flight before either finished: {before}"
        );
    }
    drop(writer);
    let mut promoted = dir.primary("1", &mut standby);
    let count = if fail_replica { 3 } else { 4 };
    promoted.check("status", &format!("generation={}", count + 1));
    promoted.count(count);
    // The new writer must also replace any orphaned private marker.
    stage_four(&mut promoted, 5);
    promoted.check("commit", "Commit");
    drop(standby);
    let mut cold = dir.start("0");
    let mut recovered = dir.primary("0", &mut cold);
    let mut ids = (1..=count).collect::<Vec<_>>();
    ids.push(5);
    let mut expected = format!("{} rows selected.\nID\n", ids.len());
    for id in ids {
        expected.push_str(&format!("{id}.000000000000000\n"));
    }
    for table in ["t", "u", "v", "w"] {
        assert_eq!(recovered.sql(&format!("select id from {table}")), expected);
    }
    println!("PASS private manifest group fail_replica={fail_replica}");
}
