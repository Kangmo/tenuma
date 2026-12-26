set pagination off
set confirm off
set environment ORACLE_HOME /home/kmkim/projs/oracle-rust/work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree
set environment LD_LIBRARY_PATH /home/kmkim/projs/oracle-rust/work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree/lib:/home/kmkim/projs/oracle-rust/work/lib-compat
break main
run -S -L system/oracle@localhost:1521/orclpdb
break nscon
continue
printf "=== FIRST nscon ===\n"
bt 12
printf "ctx+0x90=%p struct=%p byte9=0x%x\n", *(void**)(\$rdi+0x90), *(void**)*(void**)(\$rdi+0x90)+0x58, *(unsigned char*)(*(void**)*(void**)(\$rdi+0x90)+0x58+9)
continue
printf "=== SECOND nscon ===\n"
bt 12
continue
