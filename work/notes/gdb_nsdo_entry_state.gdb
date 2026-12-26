set pagination off
set confirm off
set environment ORACLE_HOME /home/kmkim/projs/oracle-rust/work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree
set environment LD_LIBRARY_PATH /home/kmkim/projs/oracle-rust/work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree/lib:/home/kmkim/projs/oracle-rust/work/lib-compat
break main
run -S -L system/oracle@localhost:1521/orclpdb
break nsdo
continue
printf "nsdo rdi=%p rsi=%p rdx=%p rcx=%p\n", $rdi, $rsi, $rdx, $rcx
x/16gx $rdi
continue
