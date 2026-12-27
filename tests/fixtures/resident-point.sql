create table inventory (depot number, sku number, qty number, label varchar2(20))
insert into inventory values (1,7,50,'test'),(2,7,3,'q'),(3,8,null,null)
select qty,label from inventory where sku=7 and depot=1
select qty,label from inventory where sku=8 and depot=3
select count(*) as low from inventory where depot=1 and qty<60
select count(*) as low from inventory where depot=1 and qty<5
