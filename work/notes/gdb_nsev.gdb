set pagination off
set confirm off
set environment ORACLE_HOME /home/kmkim/projs/oracle-rust/work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree
set environment LD_LIBRARY_PATH /home/kmkim/projs/oracle-rust/work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree/lib:/home/kmkim/projs/oracle-rust/work/lib-compat
break main
run -S -L system/oracle@localhost:1521/orclpdb
break nsevSetNT
continue
printf "HIT nsevSetNT rdi=%p rsi=%p\n", $rdi, $rsi
printf "rsi->field_8 = %p\n", *(void**)((char*)$rsi+8)
printf "rsi->field_80(+0x50) = %p\n", *(void**)((char*)$rsi+0x50)
printf "rsi->field_70(+0x48) = %p\n", *(void**)((char*)$rsi+0x48)
set $f8 = *(void**)((char*)$rsi+8)
printf "*(field_8+0x318) = %p\n", *(void**)((char*)$f8+0x318)
printf "field_8[0x12c]=0x%x field_8[0x12f]=0x%x\n", *(unsigned short*)((char*)$f8+0x258), *(unsigned int*)((char*)$f8+0x25e)
finish
printf "nsevSetNT returned rax=%p\n", $rax
continue
