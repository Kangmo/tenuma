# Watch the nscon gate byte during a sqlplus connect.
#
# The byte lives at:
#   session_context (rdi) -> +0x90  descriptor owner struct
#   descriptor owner     -> +0x58  packet descriptor struct
#   packet descriptor    -> +9     gate byte (bits 0x01 and 0x40 arm the
#                                   type-9 ACCEPT handler in nscon)
#
# The watchpoint is armed at the first nsdo entry so writes before the
# first nscon call are also caught. Run with work/notes/run_gdb.sh
# (server launched separately on :1521).
set pagination off
set confirm off
set environment ORACLE_HOME /home/kmkim/projs/oracle-rust/work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree
set environment LD_LIBRARY_PATH /home/kmkim/projs/oracle-rust/work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree/lib:/home/kmkim/projs/oracle-rust/work/lib-compat
break main
run -S -L system/oracle@localhost:1521/orclpdb
break nsdo
commands
silent
set $descriptor_owner = *(void***)($rdi + 0x90)
set $packet_descriptor = *(void**)((char*)$descriptor_owner + 0x58)
printf "nsdo: session_context=%p descriptor_owner=%p packet_descriptor=%p gate_byte=0x%x\n", $rdi, $descriptor_owner, $packet_descriptor, *(unsigned char*)((char*)$packet_descriptor + 9)
watch -location *(unsigned char*)((char*)$packet_descriptor + 9)
continue
end
continue
