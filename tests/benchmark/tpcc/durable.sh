#!/usr/bin/env bash
# Compare the real Unix-socket endpoint with a verified text replay, then
# SIGKILL only the disposable primary started below and compare every row.
set -euo pipefail
oracle=$PWD/target/release/tenuma
check_shared=false
if [[ $# == 2 && $2 == --check-shared ]]; then
    check_shared=true
    trace_check=$(realpath "$(dirname "$0")/receive.awk")
    # Both verified nine-table responses fit in one 8 MiB slot.
    export ORACLE_SHARED_REPLY_BYTES=$((8 * 1024 * 1024))
elif [[ $# != 1 ]]; then
    echo "usage: $0 TRACE_DIRECTORY [--check-shared]" >&2
    exit 2
fi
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
# Trace just the CLI. A regular file avoids the separate pipe splice path.
check_transfer() {
    local mode=$1 stage=$2 sql=$3 expected=$4
    local base=$dir/$stage-$mode
    local options=()
    if [[ $mode == mapped ]]; then options+=(--shared-replies); fi
    timeout 45 strace -qq -yy -s 0 -o "$base.trace" \
        -e trace=recvfrom,recvmsg,read,readv,recvmmsg,splice,mmap \
        "$oracle" --connect "$dir" "${options[@]}" --batch-workers "${WORKERS:-4}" \
        <"$sql" >"$base.out"
    cmp "$expected" "$base.out"
    awk -v mode="$mode" -v stage="$stage" -v output="$(wc -c <"$expected")" \
        -f "$trace_check" "$base.trace"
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
if $check_shared; then
    check_transfer mapped workload workload.sql replies.expected
else
    client --batch-workers "${WORKERS:-4}" <workload.sql >"$dir/replies"
    cmp replies.expected "$dir/replies"
fi
echo STATUS | client | grep -x 'PRIMARY member=0 generation=3'
cleanup
start 1 3
client <tables.sql >"$dir/tables"
cmp tables.expected "$dir/tables"
if $check_shared; then
    check_transfer socket recovered tables.sql tables.expected
    check_transfer mapped recovered tables.sql tables.expected
    echo STATUS | client | grep -x 'PRIMARY member=1 generation=3'
fi
echo "PASS durable batch, every reply and all nine recovered tables"
