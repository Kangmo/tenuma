use std::io::Write;
use std::process::{Command, Stdio};

fn session(sql: &str) -> (String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_oracle"))
        .args(["--sql", "--memory", "--numa", "off"])
        .env("ORACLE_PLSQL_TRACE", "1")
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
    let result = child.wait_with_output().unwrap();
    let trace = String::from_utf8(result.stderr).unwrap();
    assert!(result.status.success(), "{trace}");
    (String::from_utf8(result.stdout).unwrap(), trace)
}

#[test]
fn general_and_numeric_blocks_run_native_code() {
    let (out, trace) = session("\
declare s varchar2(40) := 'v'; begin for i in reverse 1..4 loop if i=2 then exit; end if; s:=s||i; end loop; case s when 'v43' then dbms_output.put_line('matched'); else dbms_output.put_line('missed'); end case; end;
begin dbms_output.put_line(1.0/0.0); end;
begin dbms_output.put_line('first'); raise zero_divide; exception when zero_divide then dbms_output.put_line('handled');end;
create or replace function pl_nested(i number) return number is begin if i=0 then return 5; end if; return 1+pl_nested(i-1); end;
begin dbms_output.put_line('result='||pl_nested(3));end;
");
    assert_eq!(
        out.trim(),
        "matched\nORA-01476: divisor is equal to zero\nfirst\nhandled\nFunction created\nresult=8"
    );
    assert_eq!(
        trace.matches("plsql-native: block bytes=").count(),
        7,
        "{trace}"
    );
    assert_eq!(
        trace.matches("plsql-native: numeric status=").count(),
        1,
        "{trace}"
    );
}

#[test]
fn nested_exit_return_and_handler_unwind_scopes_without_replaying_dml() {
    let (out, trace) = session("\
create table native_pl (id number)
declare i number := 9; begin for i in 1..5 loop begin insert into native_pl values (i); exit when i=2; end; end loop; dbms_output.put_line('outer='||i); end;
declare n number; begin select count(*) into n from native_pl; dbms_output.put_line('count='||n); end;
declare i number := 7; begin for i in 1..3 loop raise zero_divide; end loop; exception when value_error then dbms_output.put_line('wrong'); when zero_divide then dbms_output.put_line('caught='||i); end;
create or replace function nested_ret return number is begin for i in 4..9 loop begin return i; end; end loop; end;
begin dbms_output.put_line('ret='||nested_ret());end;
");
    assert!(out.contains("outer=9\ncount=2"), "{out}");
    assert!(out.contains("caught=7"), "{out}");
    assert!(out.contains("ret=4"), "{out}");
    assert!(!out.contains("wrong") && !out.contains("ORA-"), "{out}");
    assert!(trace.contains("plsql-native: block bytes="), "{trace}");
}

#[test]
fn mixed_while_loop_and_cursor_control_flow() {
    let (out, trace) = session("\
create table native_cursor (id varchar2(8))
insert into native_cursor values('1'),('2'),('3')
declare c cursor is select id from native_cursor order by id; n varchar2(8); s varchar2(30):=''; begin open c; loop fetch c into n; exit when c%notfound; s:=s||n; end loop; close c; while length(s)<5 loop s:=s||'x'; end loop; dbms_output.put_line(s); end;
");
    assert!(out.contains("123xx"), "{out}");
    assert!(trace.contains("plsql-native: block bytes="), "{trace}");
}

#[test]
fn numeric_limits_apply_per_loop_and_for_scopes_do_not_leak() {
    let (out, trace) = session("\
declare x number := 0; begin for i in 1..100000 loop x:=x+1; end loop; dbms_output.put_line(x); end;
declare x number := 0; begin for i in 1..500 loop for j in 1..250 loop x:=x+1; end loop; end loop; dbms_output.put_line(x); end;
declare i number := 37; begin for i in 1..2 loop null; end loop; dbms_output.put_line(i); end;
declare x number := 0; begin while x<100000 loop x:=x+1; end loop; dbms_output.put_line(x); end;
begin loop null; end loop; end;
");
    assert_eq!(
        out.trim(),
        "100000\n125000\n37\n100000\nORA-06502: PL/SQL: numeric or value error"
    );
    assert_eq!(
        trace.matches("plsql-native: numeric status=0").count(),
        3,
        "{trace}"
    );
    assert_eq!(
        trace.matches("plsql-native: numeric status=2").count(),
        1,
        "{trace}"
    );
}

#[test]
fn cursor_bindings_and_bare_raise_follow_block_scope() {
    let (out, trace) = session("\
create table scopes(id varchar2(1))
insert into scopes values('a'),('b')
declare c cursor is select id from scopes order by id; s varchar2(1); begin open c; fetch c into s; dbms_output.put_line(s); declare c cursor is select id from scopes where id='a'; begin open c; fetch c into s; close c; end; fetch c into s; dbms_output.put_line(s); close c; end;
begin begin raise zero_divide; exception when zero_divide then raise; end; exception when zero_divide then dbms_output.put_line('caught'); end;
");
    assert!(out.ends_with("a\nb\ncaught\n"), "{out}");
    assert_eq!(
        trace.matches("plsql-native: block bytes=").count(),
        4,
        "{trace}"
    );
}

#[test]
fn standard_cursor_declarations_use_native_scope_and_query_stages() {
    let (out, trace) = session(concat!(
        "create table pending(id int, v varchar2(16))\n",
        "insert into pending values(3,'c'),(2,'b'),(1,'a')\n",
        "declare cursor q is select v from pending order by id; x varchar2(16); ",
        "begin open q; fetch q into x; dbms_output.put_line(x||':'||q%rowcount); ",
        "declare cursor q is select v from pending where id=3; ",
        "begin open q; fetch q into x; dbms_output.put_line(x); ",
        "raise zero_divide; exception when zero_divide then null; end; ",
        "fetch q into x; dbms_output.put_line(x||':'||q%rowcount); close q; ",
        "dbms_output.put_line('closed='||q%isopen); end;\n",
        "declare x varchar2(16); cursor q is select v from pending where id=1 ",
        "union all select v from pending where id>1 order by v desc ",
        "offset 1 rows fetch next 1 rows only; begin open q; fetch q into x; ",
        "dbms_output.put_line(x||':'||q%found); fetch q into x; ",
        "dbms_output.put_line('end='||q%notfound); close q; end;\n",
        "create or replace procedure pc is cursor q is select v from pending ",
        "order by id desc; x varchar2(16); begin open q; fetch q into x; ",
        "close q; dbms_output.put_line(x); end;\n",
        "begin pc(); end;\n",
        "declare q cursor is select v from pending where id=2; x varchar2(16); ",
        "begin open q; fetch q into x; close q; dbms_output.put_line(x); end;\n",
    ));
    assert_eq!(
        out.trim(),
        concat!(
            "Table PENDING created\n3 rows inserted\na:1\nc\nb:2\nclosed=false\n",
            "b:true\nend=true\nProcedure created\nc\nb"
        )
    );
    assert_eq!(
        trace.matches("plsql-native: block bytes=").count(),
        6,
        "{trace}"
    );
}

#[test]
fn cursor_prefix_preserves_variable_and_quoted_names() {
    let (out, _) = session(concat!(
        "declare cursor varchar2(8):='plain'; begin dbms_output.put_line(cursor); end;\n",
        "declare cursor \"TYPE\" is select 'typed' as a from dual; x varchar2(16); ",
        "begin open \"TYPE\"; fetch \"TYPE\" into x; close \"TYPE\"; dbms_output.put_line(x); end;\n",
    ));
    assert_eq!(out.trim(), "plain\ntyped");
}
