create table native_dml (k number primary key, v varchar2(20))
insert into native_dml values (1,'a'),(2,'b'),(3,'c')
update native_dml set v=upper(v) where k>=2
delete from native_dml where k=3
select v from native_dml union all select 'd' from dual union all select 'e' from dual
