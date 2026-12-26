set pagination off
set confirm off
set environment ORACLE_HOME /home/kmkim/projs/oracle-rust/work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree
set environment LD_LIBRARY_PATH /home/kmkim/projs/oracle-rust/work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree/lib:/home/kmkim/projs/oracle-rust/work/lib-compat
break main
run -S -L system/oracle@localhost:1521/orclpdb
break nserrbc
commands
silent
printf "nserrbc rdi=%p rsi=0x%x rdx=0x%x rcx=0x%x r8=0x%x r9=0x%x\n", $rdi,$rsi,$rdx,$rcx,$r8,$r9
bt 12
continue
end
continue
