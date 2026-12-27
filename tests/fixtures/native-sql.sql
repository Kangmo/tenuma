create table n_jit (k number, v varchar2(20))
insert into n_jit values (1,'ab'),(2,null),(3,'xy')
update n_jit set v=upper(v) where k=1
select k, case when v is null then 'missing' else v||'!' end as v from n_jit order by k
select count(*)+1 as n from n_jit having count(*)>1
delete from n_jit where k=2
select count(*) from n_jit
