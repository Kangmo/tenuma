create table jobs(id int, branch int, priority int, finished int)
insert into jobs values (71,1,5,null),(7,1,5,null),(18,1,null,null),(90,1,8,1),(25,2,20,null)
select id,priority from jobs where branch=1 and finished is null order by priority desc nulls last fetch first 1 rows only
select id,priority from jobs where branch=1 order by 2 desc nulls first fetch first 1 rows only
select id,priority from jobs where branch=1 order by 2 desc nulls last,1
select id,priority from jobs where branch=1 and finished is null order by priority desc nulls last fetch first 1 rows with ties
select id from jobs where branch=2 order by 2
select id as winner, priority as score from jobs where branch=1 order by score desc nulls last fetch first 1 rows only
select id from jobs where branch=3 order by id fetch first 1 rows only
insert into jobs values (2,2,'low',null)
select id,priority from jobs where branch=2 order by priority fetch first 1 rows only
