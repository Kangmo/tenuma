declare v varchar2(40):='Hi'; begin dbms_output.put_line(case when length(v)=2 then upper(v)||'!' else 1/0 end); end;
begin if 2 in (1,2,1/0) then dbms_output.put_line('hit'); end if; if null not in (1,1/0) then dbms_output.put_line('miss'); end if; end;
declare s varchar2(10):='ab'; begin if s like 'a%' and length(s) between 1 and 3 then dbms_output.put_line(case s when 'ab' then 'case' else 'no' end); end if; end;
begin dbms_output.put_line('div='||(10/0)); exception when zero_divide then dbms_output.put_line('caught');end;
create or replace function native_default(x number, y number default 4) return number is begin return x+y;end;
begin dbms_output.put_line('call='||native_default(2));end;
