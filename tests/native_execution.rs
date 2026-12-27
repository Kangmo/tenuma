use std::io::Write;
use std::process::{Command, Stdio};

fn execute(sql: &str) -> (String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_oracle"))
        .args(["--sql", "--memory", "--numa", "off"])
        .env("ORACLE_PLSQL_TRACE", "1")
        .env("ORACLE_SQL_TRACE", "1")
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
    let output = child.wait_with_output().unwrap();
    let trace = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "{trace}");
    (String::from_utf8(output.stdout).unwrap(), trace)
}
#[test]
fn compiled_procedural_branches_and_default_arguments() {
    let (out, trace) = execute(include_str!("fixtures/native-expr.sql"));
    assert_eq!(
        out.trim(),
        "HI!\nhit\ncase\ncaught\nFunction created\ncall=6"
    );
    assert!(trace.contains("plsql-native: expression bytes="), "{trace}");
}
#[test]
fn compiled_statements_pipeline_and_typed_expressions() {
    let (out, trace) = execute(include_str!("fixtures/native-sql.sql"));
    assert!(
        !out.contains("ORA-")
            && out.contains("AB!")
            && out.contains("missing")
            && out.contains("xy!"),
        "{out}"
    );
    assert_eq!(trace.matches("sql-native: statement").count(), 7, "{trace}");
    assert!(
        trace.contains("sql-native: pipeline") && trace.contains("sql-native: expression"),
        "{trace}"
    );
}

#[test]
fn zero_with_ties_never_reads_a_negative_cutoff() {
    let (out, trace) = execute("select 1 as n from dual order by n fetch first 0 rows with ties\n");
    assert_eq!(out.trim(), "0 rows selected.", "{trace}");
}

#[test]
fn generated_write_loops_and_compound_plan() {
    let (out, trace) = execute(include_str!("fixtures/mutations.sql"));
    assert!(out.contains("4 rows selected.\nV\na\nB\nd\ne"), "{out}");
    assert_eq!(trace.matches("sql-native: mutation").count(), 3, "{trace}");
    assert_eq!(trace.matches("sql-native: compound").count(), 1, "{trace}");
}

#[test]
fn window_and_prior_read_compiled_input_slots() {
    let (out, trace) = execute(include_str!("fixtures/analytics.sql"));
    assert!(
        out.contains("ID | LEVEL") && out.contains(" | 11\n") && out.contains(" | 13\n"),
        "{out}"
    );
    assert!(trace.contains("sql-native: inputs=1"), "{trace}");
}

#[test]
fn resident_machine_loop_rebinds_columns_and_literals() {
    let (out, trace) = execute(include_str!("fixtures/resident-point.sql"));
    assert!(out.contains("50.000000000000000 | test"), "{out}");
    assert!(out.contains("NULL | NULL"), "{out}");
    assert!(
        out.contains("LOW\n1\n") && out.contains("LOW\n0\n"),
        "{out}"
    );
    assert_eq!(
        trace.matches("sql-native: resident bytes=").count(),
        4,
        "{trace}"
    );
    let (out, trace) = execute(
        "create table t(a int, b int)\ninsert into t values (1,2)\n\
         select a from t where b=2\ndrop table t\ncreate table t(b int, a int)\n\
         insert into t values (2,3)\nselect a from t where b=2\n\
         select a+1 from t where b=2\n",
    );
    assert!(
        out.contains("A\n1.") && out.contains("A\n3.") && out.contains("\n4."),
        "{out}"
    );
    assert_eq!(trace.matches("sql-native: resident bytes=").count(), 2);
    assert!(trace.contains("sql-native: pipeline"));
}

#[test]
fn packed_counts_track_versions_thresholds_and_lane_boundaries() {
    let values = (0..101)
        .map(|i| format!("({},{i})", i % 2))
        .collect::<Vec<_>>()
        .join(",");
    let sql = format!(
        "create table stock(branch int, qty int)\ninsert into stock values {values}\n\
         select count(*) as low from stock where branch=1 and qty<51\n\
         select count(*) as low from stock where branch=1 and qty<=51\n\
         select count(*) as low from stock where branch=0 and qty>=98\n\
         select count(*) as low from stock where branch=0 and qty>98\n\
         savepoint before_update\nupdate stock set qty=4 where qty=100\n\
         select count(*) as low from stock where branch=0 and qty>=98\nrollback to before_update\n\
         select count(*) as low from stock where branch=0 and qty>=98\n\
         insert into stock values (0,108)\n\
         select count(*) as low from stock where branch=0 and qty>=98\n\
         insert into stock values (0,null)\n\
         select count(*) as low from stock where branch=0 and qty>=98\n\
         select count(*) as low from stock where qty=5 and branch<2\n"
    );
    let (out, trace) = execute(&sql);
    let counts: Vec<_> = out
        .split("LOW\n")
        .skip(1)
        .map(|s| s.lines().next().unwrap())
        .collect();
    assert_eq!(
        counts,
        ["25", "26", "2", "1", "1", "2", "3", "3", "1"],
        "{out}"
    );
    assert_eq!(
        trace.matches("sql-native: packed-count").count(),
        7,
        "{trace}"
    );
    assert_eq!(
        trace.matches("sql-native: resident bytes=").count(),
        2,
        "{trace}"
    );
}

#[test]
fn ordered_resident_reads_preserve_nulls_ties_and_invalid_keys() {
    let (out, trace) = execute(include_str!("fixtures/resident-ordered.sql"));
    let ids: Vec<_> = out
        .lines()
        .filter_map(|line| {
            let (id, _) = line.split_once(" | ")?;
            id.parse::<f64>().ok().map(|n| n as i32)
        })
        .collect();
    assert_eq!(ids, [71, 18, 90, 7, 71, 18, 71, 7, 90, 25], "{out}");
    assert!(out.contains("WINNER | SCORE") && out.contains("0 rows selected."));
    assert!(out.contains("ORA-00904: invalid identifier: 2"), "{out}");
    assert_eq!(
        trace.matches("sql-native: resident-order").count(),
        6,
        "{trace}"
    );
    assert_eq!(trace.matches("sql-native: pipeline").count(), 1, "{trace}");
}

#[test]
fn merge_binds_qualified_targets_before_updating_rows() {
    let sql = "create table dest(k int primary key,v int not null,prev int)
insert into dest values(1,20,0),(2,10,0)
create table src(k int,delta int)
insert into src values(1,5),(2,10),(3,15)
merge into dest d using src s on (d.k=s.k) when matched then update set d.v=d.v+s.delta,d.prev=d.v when not matched then insert(k,v,prev) values(s.k,s.delta,0)
select k,v,prev from dest order by k
merge into dest using src on (dest.k=src.k) when matched then update set dest.v=dest.v+src.delta,prev=dest.v
select v,prev from dest where k=1
begin merge into dest d using src s on (d.k=s.k) when matched then update set d.v=s.delta; end;
select v,prev from dest where k=2
";
    let (out, trace) = execute(sql);
    assert!(!out.contains("ORA-"), "{out}");
    assert!(out.contains("2 rows updated; 1 row inserted"), "{out}");
    assert!(
        out.contains("1.000000000000000 | 25.000000000000000 | 20.000000000000000"),
        "{out}"
    );
    assert!(
        out.contains("3.000000000000000 | 15.000000000000000 | 0.000000000000000"),
        "{out}"
    );
    assert!(
        out.contains("30.000000000000000 | 25.000000000000000"),
        "{out}"
    );
    assert!(
        out.contains("10.000000000000000 | 20.000000000000000"),
        "{out}"
    );
    assert!(trace.contains("sql-native: statement"), "{trace}");
}

#[test]
fn merge_rejects_unknown_targets_even_without_source_rows() {
    let (out, _) = execute(
        "create table dest(k int primary key,v int not null)
create table src(k int,v int)
insert into dest values(1,10),(2,20)
merge into dest d using src s on (d.k=s.k) when matched then update set missing=1
merge into dest d using src s on (d.k=s.k) when not matched then insert(k,ghost) values(s.k,1)
insert into src values(1,5),(2,null)
merge into dest d using src s on (d.k=s.k) when matched then update set s.v=7
merge into dest d using src s on (d.k=s.k) when matched then update set d.v=1,d.missing=2
merge into dest d using src s on (d.k=s.k) when matched then update set d.v=s.v
select k,v from dest order by k
",
    );
    assert_eq!(out.matches("ORA-00904").count(), 4, "{out}");
    assert_eq!(out.matches("ORA-01400").count(), 1, "{out}");
    assert!(!out.contains("rows updated"), "{out}");
    assert!(
        out.contains("1.000000000000000 | 10.000000000000000"),
        "{out}"
    );
    assert!(
        out.contains("2.000000000000000 | 20.000000000000000"),
        "{out}"
    );
}

#[test]
fn merge_keeps_quoted_dots_in_destination_names() {
    use oracle_rust::{sql::run_sql_with, store::Store};

    let mut store = Store::memory();
    for statement in [
        r#"create table dest(k int primary key,"cost.v" int)"#,
        "create table src(k int,v int)",
        "insert into dest values(1,0)",
        "insert into src values(1,10),(2,20)",
        r#"merge into dest d using src s on (d.k=s.k) when matched then update set d."cost.v"=s.v when not matched then insert(d.k,d."cost.v") values(s.k,s.v)"#,
    ] {
        let reply = run_sql_with(statement, &mut store);
        assert!(!reply.contains("ORA-"), "{statement}: {reply}");
    }
    for (clause, code) in [
        (r#"when matched then update set d."cost.v" 5"#, "ORA-00927"),
        (
            r#"when not matched then insert(s.k,d."cost.v") values(s.k,1)"#,
            "ORA-00904",
        ),
    ] {
        let sql = format!("merge into dest d using src s on (d.k=s.k) {clause}");
        let reply = run_sql_with(&sql, &mut store);
        assert!(reply.contains(code), "{reply}");
    }
    let rows = &store.db.table("DEST").unwrap().rows;
    let costs: Vec<_> = rows
        .iter()
        .map(|row| row[1].to_text().parse::<f64>().unwrap())
        .collect();
    assert_eq!(costs, [10., 20.]);
}

#[test]
fn quoted_columns_are_distinct_from_keywords_wildcards_and_suffixes() {
    let (out, _) = execute(
        r#"create table dest(k int primary key,"cost.v" int,v int,"NULL" int,"NEXTVAL" int,"열""이름" int,"*" int)
insert into dest values(1,10,99,20,30,40,50)
select * from dest
select dest.* from dest
select "cost.v",v,"NULL",dest."NEXTVAL","열""이름","*" from dest
select dest."cost.v",v from dest where "cost.v"=10
select "cost.v"+5 as total from dest where k=1
select "cost.v" from dest where "cost.v" is not null order by 1
"#,
    );
    let rows: Vec<Vec<_>> = out
        .lines()
        .filter(|line| line.starts_with(|c: char| c.is_ascii_digit()) && !line.contains("row"))
        .map(|line| {
            line.split(" | ")
                .map(|value| value.parse::<f64>().unwrap())
                .collect()
        })
        .collect();
    assert_eq!(
        rows,
        [
            vec![1., 10., 99., 20., 30., 40., 50.],
            vec![1., 10., 99., 20., 30., 40., 50.],
            vec![10., 99., 20., 30., 40., 50.],
            vec![10., 99.],
            vec![15.],
            vec![10.]
        ],
        "{out}"
    );
    assert!(
        out.contains("\ncost.v | V | NULL | NEXTVAL | 열\"이름 | *\n"),
        "{out}"
    );
    assert!(!out.contains("ORA-"), "{out}");
}

#[test]
fn qualified_quoted_columns_keep_their_owner_in_joins() {
    let (out, _) = execute(
        r#"create table dest(k int primary key,"cost.v" int,v int)
create table prices(k int,"cost.v" int)
insert into dest values(1,10,99)
insert into prices values(1,55)
select dest."cost.v", prices."cost.v" from dest join prices on dest.k=prices.k
select dest."cost.v", prices."cost.v" from dest join prices using(k)
"#,
    );
    assert_eq!(
        out.matches("10.000000000000000 | 55.000000000000000")
            .count(),
        2,
        "{out}"
    );
}

#[test]
fn quoted_keys_and_payloads_bind_in_prepared_native_queries() {
    use oracle_rust::sql::{
        batch::{parse_batch, Batch},
        run_sql_with,
    };
    use oracle_rust::store::Store;
    let mut store = Store::memory();
    for sql in [
        r#"create table dest(k int primary key,"cost.v" int,v int)"#,
        "insert into dest values(1,10,99),(2,11,98)",
    ] {
        assert!(!run_sql_with(sql, &mut store).contains("ORA-"));
    }
    let statements = parse_batch(
        &[
            r#"select "cost.v" from dest where k=2"#,
            r#"select v from dest where "cost.v"=10"#,
            r#"select "cost.v" from dest where v=99"#,
        ],
        1,
    )
    .unwrap();
    let rows = Batch::prepare_executable(&mut store, &statements, 1)
        .unwrap()
        .execute()
        .unwrap();
    for (reply, expected) in rows.iter().zip([11., 99., 10.]) {
        assert_eq!(
            reply.lines().last().unwrap().parse::<f64>().unwrap(),
            expected,
            "{reply}"
        );
    }
}

#[test]
fn quoted_owners_bind_after_from_and_do_not_leak_between_queries() {
    let (out, _) = execute(
        r#"create table dest(k int primary key,"cost.v" int,v int)
create table prices(k int,"cost.v" int)
insert into dest values(1,10,99)
insert into prices values(1,55)
select d."cost.v",p."cost.v",p."cost.v"+d."cost.v" as total from dest d join prices p on d.k=p.k
select d.*,p.* from dest d join prices p on d.k=p.k
select p."cost.v" from prices p union all select p."cost.v" from dest p
"#,
    );
    assert!(!out.contains("ORA-"), "{out}");
    assert!(
        out.contains("10.000000000000000 | 55.000000000000000 | 65.000000000000000"),
        "{out}"
    );
    assert!(out.contains("K | cost.v | V | K | cost.v"), "{out}");
    assert!(
        out.contains("\n55.000000000000000\n10.000000000000000"),
        "{out}"
    );
}

#[test]
fn derived_names_shadow_only_inside_their_query() {
    let (out, _) = execute(
        "create table accounts(id int primary key,balance int)\n\
         insert into accounts values(1,100)\n\
         with accounts as (select 7 as id,42 as balance from dual) select balance from accounts\n\
         select balance from accounts\n\
         select * from (select 18 as balance from dual) accounts\n\
         select balance from accounts\n\
         with accounts as (select 29 as balance from dual), \
         next_query as (select balance from accounts) select * from next_query\n\
         select balance from accounts\n\
         with accounts as (select 9 as id from dual), \
         broken as (select * from absent) select * from accounts\n\
         select balance from accounts\n",
    );
    assert_eq!(out.matches("ORA-").count(), 1, "{out}");
    assert!(
        out.contains("ORA-00942: table or view does not exist (ABSENT)"),
        "{out}"
    );
    let balances: Vec<_> = out
        .lines()
        .filter_map(|line| line.parse::<f64>().ok())
        .collect();
    assert_eq!(balances, [42., 100., 18., 100., 29., 100., 100.]);
}

#[test]
fn derived_names_take_precedence_over_registered_views() {
    let (out, _) = execute(
        "create view v as select 91 as id from dual\n\
         with v as (select 17 as id from dual) select * from v\n\
         select * from v\n",
    );
    let ids: Vec<_> = out
        .lines()
        .filter_map(|line| line.parse::<f64>().ok())
        .collect();
    assert_eq!(ids, [17., 91.], "{out}");
}

#[test]
fn derived_names_resolve_in_definition_order_and_leave_synonyms_intact() {
    let (out, _) = execute(
        "create table real_t (id int)\n\
         insert into real_t values(55)\n\
         create synonym alias_t for real_t\n\
         with alias_t as (select 7 as id from dual) select * from alias_t\n\
         select * from alias_t\n\
         create view base_v as select id from real_t\n\
         create view outer_v as select id from base_v\n\
         select * from outer_v\n\
         with outer_v as (select 19 as id from dual) select * from outer_v\n\
         select * from outer_v\n\
         with named as (select 22 as id from dual) select * from (select id from named) inner_t\n",
    );
    let ids: Vec<_> = out
        .lines()
        .filter_map(|line| line.parse::<f64>().ok())
        .collect();
    assert_eq!(ids, [7., 55., 55., 19., 55., 22.], "{out}");
}

#[test]
fn unknown_destination_rejects_all_update_forms() {
    let (out, _) = execute(
        "create table target(id int primary key,qty int)\n\
         update target set ghost=9\n\
         insert into target values(1,5)\n\
         update target set qty=10,ghost=99 where id=1\n\
         update target set ghost=88 where id=1\n\
         update target set qty=20,ghost=1 where id=5\n\
         begin update target set ghost=33,qty=30 where id=1; end;\n\
         create table incoming(k int,v int)\n\
         update target set qty=9,ghost=77 from incoming where target.id=incoming.k\n\
         insert into incoming values(1,42)\n\
         update target set qty=incoming.v,ghost=98 from incoming where target.id=incoming.k\n\
         select qty from target\n",
    );
    assert_eq!(out.matches("ORA-00904").count(), 7, "{out}");
    assert_eq!(out.matches("GHOST").count(), 7, "{out}");
    assert!(out.trim_end().ends_with("QTY\n5.000000000000000"), "{out}");
}

#[test]
fn unknown_destination_rejects_inserts_before_branch_selection() {
    let (out, _) = execute(
        "create table dest(id int primary key,qty int)\n\
         create table incoming(k int,v int)\n\
         create table audit(id int)\n\
         insert into dest(id,ghost) values(1,50)\n\
         insert into dest(id,ghost) values(2,60) returning id\n\
         insert into dest(id,ghost) select k,v from incoming\n\
         insert all into audit values(k) into dest(id,ghost) values(k+2,v) select k,v from incoming\n\
         insert into incoming values(1,11)\n\
         insert into dest(id,ghost) select k+2,v from incoming\n\
         insert all into audit values(k) into dest(id,ghost) values(k+3,v) select k,v from incoming\n\
         insert first when k=1 then into audit values(k+1) into dest(id,ghost) values(k+4,v) select k,v from incoming\n\
         select count(*) from dest\n\
         select count(*) from audit\n\
         insert into dest(qty,id) select v,k from incoming\n\
         select * from dest\n",
    );
    assert_eq!(
        out.matches("ORA-00904: invalid identifier: GHOST").count(),
        7,
        "{out}"
    );
    assert_eq!(out.matches("COUNT(*)\n0\n").count(), 2, "{out}");
    assert!(
        out.trim_end()
            .ends_with("ID | QTY\n1.000000000000000 | 11.000000000000000"),
        "{out}"
    );
}

#[test]
fn bound_insert_slots_preserve_defaults_and_shared_target_constraints() {
    let (out, _) = execute(
        "create table dest(id int primary key,v int default 17)\n\
         create synonym alias_dest for dest\n\
         insert into dest(id) values(1)\n\
         insert into alias_dest(v,id) values(null,2)\n\
         insert into dest(v,id) select 35,3 from dual\n\
         insert all into dest(id,v) values(k,v) into alias_dest(v,id) values(v+1,k+1) \
             select 4 as k,40 as v from dual\n\
         insert all into dest(id,v) values(k,v) into alias_dest(v,id) values(v,k) \
             select 6 as k,60 as v from dual\n\
         select * from dest order by id\n",
    );
    assert_eq!(out.matches("ORA-").count(), 1, "{out}");
    assert!(out.contains("ORA-00001: unique constraint violated"), "{out}");
    assert!(out.trim().ends_with(
        "5 rows selected.\nID | V\n\
         1.000000000000000 | 17.000000000000000\n\
         2.000000000000000 | NULL\n\
         3.000000000000000 | 35.000000000000000\n\
         4.000000000000000 | 40.000000000000000\n\
         5.000000000000000 | 41.000000000000000"
    ), "{out}");
}

#[test]
fn native_prefix_counts_follow_edits_and_rollback() {
    let rows = (0..1024)
        .map(|i| format!("({i},7,{})", i % 16 - 8))
        .collect::<Vec<_>>()
        .join(",");
    let mut sql = format!(
        "create table bins(id number,branch number,qty number)\ninsert into bins values {rows}\n"
    );
    let low = "select count(*) as low from bins where branch=7 and qty";
    for predicate in [
        "<4", "<=4", ">4.5", ">=4.5", "<0.25", "<=0.25", ">=1000", "<1000",
    ] {
        sql.push_str(&format!("{low}{predicate}\n"));
    }
    sql.push_str(&format!(
        "savepoint edit\nupdate bins set qty=4.5 where id=0\n{low}<4\n\
         rollback to edit\n{low}<4\ninsert into bins values (1024,7,2)\n{low}<4\n\
         update bins set branch=8 where id=1\n{low}<4\n\
         insert into bins values (1025,7,null)\n{low}<4\n"
    ));
    let (out, trace) = execute(&sql);
    assert!(!out.contains("ORA-"), "{out}");
    let counts = out
        .split("LOW\n")
        .skip(1)
        .map(|s| s.lines().next().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        counts,
        [
            "768", "832", "192", "192", "576", "576", "0", "1024", "767", "768", "769", "768",
            "768"
        ]
    );
    assert_eq!(trace.matches("sql-native: packed-count").count(), 12);
    assert_eq!(trace.matches("path=prefix").count(), 11, "{trace}");
}
