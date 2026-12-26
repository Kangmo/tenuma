#!/bin/bash
cd $HOME/projs/oracle-rust
./target/release/oracle -d $HOME/projs/oracle-rust/work/dbms-data > work/notes/gdb_srv.log 2>&1 &
SRV=$!
sleep 1
echo "select 1 from dual;" | timeout 30 env -i HOME=$HOME PATH=/usr/bin:/bin gdb -batch -x work/notes/gdb_recv.gdb $HOME/projs/oracle-rust/work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree/bin/sqlplus > work/notes/gdb_recv.log 2>&1
kill $SRV 2>/dev/null
grep -E 'nsck16|0x[0-9a-f]+:|ORA-|returned' work/notes/gdb_recv.log | head
echo ---SRV---; cat work/notes/gdb_srv.log
