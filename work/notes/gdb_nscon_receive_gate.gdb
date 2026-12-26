set pagination off
set confirm off
set environment ORACLE_HOME /home/kmkim/projs/oracle-rust/work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree
set environment LD_LIBRARY_PATH /home/kmkim/projs/oracle-rust/work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree/lib:/home/kmkim/projs/oracle-rust/work/lib-compat
break main
run -S -L system/oracle@localhost:1521/orclpdb
break *nscon+0x15d
commands
silent
printf "at nscon+0x15d r14d=0x%x\n", $r14d
continue
end
break *nscon+0x8728
commands
silent
printf "at type9 handler r14d=0x%x\n", $r14d
continue
end
continue
