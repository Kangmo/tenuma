create table tree (id number, parent number)
insert into tree values (1,null),(2,1),(3,2)
select id, level from tree start with id=1 connect by prior id=parent
select id, row_number() over(order by id)+10 as r from tree order by id
