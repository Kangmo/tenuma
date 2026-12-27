#!/usr/bin/env bash
# Compare the real Unix-socket endpoint with a verified text replay, then
# SIGKILL only the disposable primary started below and compare every row.
set -euo pipefail
oracle=$PWD/target/release/oracle
cd "${1:?expected trace directory from check.sh}"
dir=$(mktemp -d "$PWD/ha.XXXXXXXX")
pid=''
cleanup() {
    if [[ -n $pid ]]; then
        kill -KILL "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        pid=''
    fi
}
trap cleanup EXIT
trap 'exit 1' INT TERM
client() {
    timeout 45 "$oracle" --connect "$dir" "$@"
}
start() {
    "$oracle" --ha "$dir" --member "$1" >"$dir/member-$1.log" 2>&1 &
    pid=$!
    for _ in {1..100}; do
        kill -0 "$pid" || { cat "$dir/member-$1.log" >&2; exit 1; }
        if [[ -S $dir/primary.sock ]] &&
            echo STATUS | timeout 2 "$oracle" --connect "$dir" 2>/dev/null |
                grep -qx "PRIMARY member=$1 generation=$2"; then return; fi
        sleep 0.02
    done
    echo "No primary at expected generation" >&2
    exit 1
}
timeout 45 ./replay export
test -s replies.expected
test -s tables.sql
test -s tables.expected
start 0 1
{ echo BEGIN; cat load.sql; echo COMMIT; } | client > "$dir/load.log"
if grep -q '^ORA-' "$dir/load.log"; then exit 1; fi
echo STATUS | client | grep -x 'PRIMARY member=0 generation=2'
client --batch-workers "${WORKERS:-4}" <workload.sql >"$dir/replies"
cmp replies.expected "$dir/replies"
echo STATUS | client | grep -x 'PRIMARY member=0 generation=3'
cleanup
start 1 3
client <tables.sql >"$dir/tables"
cmp tables.expected "$dir/tables"
echo "PASS durable batch, every reply and all nine recovered tables"
