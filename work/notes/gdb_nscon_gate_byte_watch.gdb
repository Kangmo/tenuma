# Watch the nscon gate byte, armed at nscon+0xfd (the load of the byte).
# Same layout as gdb_nsdo_gate_byte_watch.gdb; this variant only catches
# writes after the first nscon entry, so use the nsdo variant for setters
# that run during connect setup.
set pagination off
set confirm off
set environment ORACLE_HOME /home/kmkim/projs/oracle-rust/work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree
set environment LD_LIBRARY_PATH /home/kmkim/projs/oracle-rust/work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree/lib:/home/kmkim/projs/oracle-rust/work/lib-compat
break main
run -S -L system/oracle@localhost:1521/orclpdb
break *nscon+0xfd
commands
silent
printf "nscon entry: packet_descriptor=%p gate_byte=0x%x\n", $rax, *(unsigned char*)($rax+9)
watch -location *(unsigned char*)($rax+9)
continue
end
continue
