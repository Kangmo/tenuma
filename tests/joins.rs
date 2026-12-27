use oracle_rust::{sql::run_sql_with, store::Store};

fn fixture() -> Store {
    let mut db = Store::memory();
    for sql in [
        "CREATE TABLE l (id NUMBER, k NUMBER, v VARCHAR2(10))",
        "CREATE TABLE r (id NUMBER, k NUMBER, w VARCHAR2(10))",
        "INSERT INTO l VALUES (1,1,'a'), (2,2,'b'), (NULL,3,'c')",
        "INSERT INTO r VALUES (1,1,'x'), (1,1,'y'), (NULL,3,'z'), (3,2,'q'), (1,2,'p')",
    ] {
        assert!(!run_sql_with(sql, &mut db).contains("ORA-"));
    }
    db
}

#[test]
fn outer_join_order_duplicates_and_nulls() {
    let out = run_sql_with("SELECT v,w FROM l FULL JOIN r USING (id)", &mut fixture());
    assert_eq!(
        out.lines().skip(2).collect::<Vec<_>>(),
        ["a | x", "a | y", "a | p", "b | NULL", "c | NULL", "NULL | z", "NULL | q"]
    );
}

#[test]
fn composite_keys_and_qualified_on() {
    for join in [
        "NATURAL JOIN r",
        "JOIN r USING (id,k)",
        "JOIN r ON r.id = l.id AND l.k = r.k",
    ] {
        let out = run_sql_with(&format!("SELECT v,w FROM l {join}"), &mut fixture());
        assert_eq!(
            out.lines().skip(2).collect::<Vec<_>>(),
            ["a | x", "a | y"],
            "{join}"
        );
    }
}

#[test]
fn empty_join_and_empty_sample_stay_empty() {
    let mut db = fixture();
    run_sql_with("TRUNCATE TABLE r", &mut db);
    for query in [
        "SELECT * FROM l JOIN r USING (id)",
        "SELECT * FROM l SAMPLE 0",
        "SELECT ROW_NUMBER() OVER (ORDER BY v) FROM l JOIN r USING (id)",
    ] {
        assert_eq!(
            run_sql_with(query, &mut db).trim(),
            "0 rows selected.",
            "{query}"
        );
    }
}

#[test]
fn fallback_and_composite_outer_preserve_rows() {
    let mut db = fixture();
    for (join, rows) in [
        ("JOIN r ON l.id < r.id", 2),
        ("CROSS JOIN r", 15),
        ("NATURAL LEFT JOIN r", 4),
        ("RIGHT JOIN r USING (id,k)", 5),
    ] {
        let result = run_sql_with(&format!("SELECT v,w FROM l {join}"), &mut db);
        assert!(
            result.starts_with(&format!("{rows} rows selected.")),
            "{join}: {result}"
        );
    }
}

#[test]
fn where_pushdown_keeps_owner_and_scan_positions() {
    let mut db = fixture();
    for (sql, expected) in [
        (
            "select w from l join r using(id) where v='a' and r.k=2",
            vec!["p"],
        ),
        (
            "select rownum,w from l join r using(id) where w='p'",
            vec!["3.000000000000000 | p"],
        ),
        (
            "select w from l join r using(id) where rownum=2 and v='a'",
            vec!["y"],
        ),
        (
            "select v,w from l left join r using(id) where w is null",
            vec!["b | NULL", "c | NULL"],
        ),
        (
            "select v,w from l join r using(id) where v='a' and w not in ('x',NULL)",
            vec![],
        ),
    ] {
        let result = run_sql_with(sql, &mut db);
        assert!(result.contains("rows selected."), "{sql} {result}");
        assert_eq!(
            result.lines().skip(2).collect::<Vec<_>>(),
            expected,
            "{sql}"
        );
    }
}
