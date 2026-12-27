//! Check the actual session protocol, without retrying any write.
use super::*;

fn batch(sql: &str) -> String {
    format!("@batch 2 {}\n{sql}", sql.len() + 1)
}

fn values(client: &mut Client, left: usize, right: usize) {
    let read = batch("select v from t where id=1\nselect v from u where id=1");
    let reply = |n| format!("1 rows selected.\nV\n{n}.000000000000000\n");
    assert_eq!(
        client.sql(&read),
        format!("{}\n{}", reply(left), reply(right))
    );
}

#[test]
fn mixed_autocommit_writers_use_fresh_snapshots() {
    const CLIENTS: usize = 6;
    const ROUNDS: usize = 10;
    let directory = Cluster::new("autocommit");
    let mut primary = directory.start("0");
    let mut observer = directory.primary("0", &mut primary);
    for name in ["t", "u"] {
        observer.check(
            &format!("create table {name}(id int primary key, v int)"),
            "created",
        );
        observer.check(&format!("insert into {name} values(1,0)"), "inserted");
    }
    let mut stale = Client::connect(&directory.0).unwrap();
    stale.check("begin", "Begin");
    stale.check(&batch("update t set v=900 where id=1"), "updated");

    let update = "update t set v=v+1 where id=1";
    let both = batch(&format!("{update}\nupdate u set v=v+1 where id=1"));
    let mut clients: Vec<_> = (0..CLIENTS)
        .map(|_| Client::connect(&directory.0).unwrap())
        .collect();
    let publication = fs::File::open(directory.0.join("publication.lock")).unwrap();
    publication.lock().unwrap();
    for (i, client) in clients.iter_mut().enumerate() {
        client.check("status", "generation=5");
        let request = if i % 2 == 0 { &both } else { update };
        for _ in 0..ROUNDS {
            writeln!(client.0, "{request}").unwrap();
        }
    }
    // Reading the last committed snapshot must not queue behind the writer.
    values(&mut observer, 0, 0);
    publication.unlock().unwrap();
    for (i, client) in clients.iter_mut().enumerate() {
        let expected = if i % 2 == 0 {
            "1 row updated\n1 row updated"
        } else {
            "1 row updated"
        };
        for _ in 0..ROUNDS {
            assert_eq!(client.receive(), expected);
        }
    }
    stale.check("commit", "ORA-08177");
    let total = CLIENTS * ROUNDS;
    values(&mut observer, total, total / 2);
    let rejected = batch(&format!("{update}\ninsert into u values(1,40)"));
    observer.check(&rejected, "ORA-00001");
    clients[0].check(update, "updated");
    let generation = 5 + total + 1;
    observer.check("status", &format!("generation={generation}"));
    drop(primary);
    let mut restarted = directory.start("1");
    let mut recovered = directory.primary("1", &mut restarted);
    values(&mut recovered, total + 1, total / 2);
    recovered.check("status", &format!("generation={generation}"));
}
