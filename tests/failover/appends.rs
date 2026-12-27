//! Verify the actual committed files and SQL results across process death.
use super::*;

pub(super) fn seed(client: &mut Client, table: &str) {
    client.check(
        &format!("create table {table}(id int primary key,v varchar2(50000))"),
        "created",
    );
    client.check(
        &format!("insert into {table} values(1,'{}')", "x".repeat(40000)),
        "inserted",
    );
}

#[test]
fn bounded_appends_survive_mixed_replica_damage_and_backup() {
    let dir = Cluster::new("append-recovery");
    let mut writer = dir.start("0");
    let mut client = dir.primary("0", &mut writer);
    client.check("begin", "Begin");
    seed(&mut client, "t");
    client.check("commit", "Commit");
    let mut standby = dir.standby_at(2);
    let base = fs::read(dir.0.join("copy0/table-0.0")).unwrap();
    assert!(base.len() > 40000);
    for id in 2..=4 {
        client.check(
            &format!("insert into t values({id},'서울{id}')"),
            "inserted",
        );
        for replica in ["copy0", "copy1"] {
            let path = dir.0.join(replica);
            assert!(!path.join("table-0.1").exists(), "rewrote the full table");
            assert_eq!(fs::read(path.join("table-0.0")).unwrap(), base);
            let suffix = path.join(format!("append-0.{}", id % 2));
            assert!(fs::metadata(suffix).unwrap().len() < 128);
        }
    }
    client.check("begin", "Begin");
    client.check("insert into t values(5,'private')", "inserted");
    drop(writer);
    let mut promoted = dir.primary("1", &mut standby);
    promoted.count(4);
    drop(standby);

    fs::write(dir.0.join("copy0/table-0.0"), b"bad").unwrap();
    fs::write(dir.0.join("copy1/append-0.0"), b"bad").unwrap();
    let mut cold = dir.start("0");
    let mut client = dir.primary("0", &mut cold);
    client.count(4);
    assert_eq!(
        client.sql("select id,v from t where id>1 order by id"),
        concat!(
            "3 rows selected.\nID | V\n",
            "2.000000000000000 | 서울2\n",
            "3.000000000000000 | 서울3\n",
            "4.000000000000000 | 서울4\n"
        )
    );
    let copies = Cluster::new("append-backup");
    let backup = Cluster(copies.0.join("image"));
    assert!(Command::new(ORACLE)
        .arg("--backup")
        .arg(&dir.0)
        .arg("--to")
        .arg(&backup.0)
        .status()
        .unwrap()
        .success());
    drop(cold);
    fs::write(dir.0.join("copy0/append-0.0"), b"bad").unwrap();
    dir.rejected("0");
    let mut restored = backup.start("0");
    let mut reader = backup.primary("0", &mut restored);
    reader.count(4);
    reader.check("select v from t where id=4", "서울4");
    assert!(!backup.0.join("copy0/append-0.0").exists());
}

#[test]
fn large_suffix_and_prefix_edit_rebase_into_the_inactive_slot() {
    let dir = Cluster::new("append-rebase");
    let mut writer = dir.start("0");
    let mut client = dir.primary("0", &mut writer);
    client.check("begin", "Begin");
    seed(&mut client, "t");
    client.check("commit", "Commit");
    client.check("insert into t values(2,'two')", "inserted");
    assert!(dir.0.join("copy0/append-0.0").exists());
    client.check(
        &format!("insert into t values(3,'{}')", "y".repeat(12000)),
        "inserted",
    );
    assert!(fs::metadata(dir.0.join("copy0/table-0.1")).unwrap().len() > 52000);
    client.check("insert into t values(4,'four')", "inserted");
    client.check("begin", "Begin");
    client.check("update t set v='edited' where id=2", "1 row updated");
    client.check("insert into t values(5,'five')", "inserted");
    client.check("commit", "Commit");
    drop(writer);
    let mut cold = dir.start("0");
    let mut client = dir.primary("0", &mut cold);
    client.count(5);
    client.check("select v from t where id=2", "edited");
    client.check("select v from t where id=5", "five");
}
