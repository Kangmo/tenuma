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
