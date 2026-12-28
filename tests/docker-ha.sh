#!/bin/sh
# Start only disposable members in an isolated, new directory.
set -eu
case "$#" in
    1|2) ;;
    *) echo "Expected one or two distinct NODE:CPULIST arguments" >&2; exit 2;;
esac
. tests/docker-setup.sh
# Use only container IDs created by this invocation.
mkdir -m 700 "$dir/cluster"
cluster="$dir/cluster"
first='' second='' client=''
cleanup() {
    if test -n "$client"; then kill "$client" 2>/dev/null || true; fi
    for cid in "$first" "$second"; do
        test -n "$cid" || continue
        timeout 12 docker logs "$cid" 2>&1 || true
        timeout 15 docker rm -f "$cid" >/dev/null || true
    done
}
trap cleanup EXIT
trap 'exit 1' INT TERM
launch() {
    timeout 40 docker run -d --pull never --network none --read-only \
        --cap-drop ALL --security-opt no-new-privileges --pids-limit 32 \
        --user "$(id -u):$(id -g)" --memory 256m --memory-swap 256m \
        --cpuset-mems "${2%%:*}" --cpuset-cpus "${2#*:}" \
        --mount "type=bind,src=$dir/probe,dst=/probe,readonly" \
        --mount "type=bind,src=$cluster,dst=/cluster" \
        --entrypoint /probe/loader "$IMAGE" --library-path /probe/lib /probe/tenuma \
        --ha /cluster --member "$1" --numa auto
}
verify_masks() {
    pid=$(timeout 10 docker inspect --format '{{.State.Pid}}' "$1")
    grep 'allowed_list' "/proc/$pid/status"
    test "$(awk '/^Mems_allowed_list:/ {print $2}' "/proc/$pid/status")" = "${2%%:*}"
    test "$(awk '/^Cpus_allowed_list:/ {print $2}' "/proc/$pid/status")" = "${2#*:}"
}
sql() {
    timeout 6 target/release/tenuma --connect "$cluster"
}
primary() {
    for attempt in $(seq 1 80); do
        status=$(echo STATUS | sql 2>/dev/null) || status=''
        case "$status" in
            "PRIMARY member=$1 generation="*) echo "$status"; return 0;;
        esac
        sleep 0.1
    done
    echo "Missing primary $1, last status $status" >&2
    return 1
}
caught_up() {
    status=$(echo STATUS | sql)
    generation=${status##*=}
    for attempt in $(seq 1 40); do
        timeout 10 docker logs "$1" >"$dir/standby.log" 2>&1
        if grep -x "standby member=$2 generation=$generation" "$dir/standby.log"; then return 0; fi
        sleep 0.1
    done
    return 1
}
expect_rows() {
    rows=$(echo 'select id from t order by id' | sql)
    echo "$rows"
    test "$rows" = "$1"
    verify_batch
}
kill_member() {
    echo "SIGKILL $1"
    timeout 20 docker kill --signal KILL "$1" >/dev/null
    test "$(timeout 10 docker inspect --format '{{.State.ExitCode}}' "$1")" = 137
}
# Verify both sides of one multi-worker publication on every successor.
batch() {
    timeout 12 target/release/tenuma --connect "$cluster" --batch-workers 2
}
verify_batch() {
    actual=$(printf '%s\n' 'select v from batch_a where id=1' 'select v from batch_b where id=1' \
        'select v from batch_a where id=9007199254740993' 'select v from batch_b where id=2' | batch)
    test "$actual" = '1 rows selected.
V
-7.000000000000000

1 rows selected.
V
4.000000000000000

1 rows selected.
V
9.000000000000000

1 rows selected.
V
-9007199254740993'
}
first=$(launch 0 "$1")
primary 0
verify_masks "$first" "$1"
printf '%s\n' 'create table batch_a(id int primary key,v int)' \
    'create table batch_b(id int primary key,v int)' | sql
printf '%s\n' 'insert into batch_a values(1,-7),(9007199254740992,8),(9007199254740993,9)' \
    'insert into batch_b values(1,+4),(2,-9007199254740993)' | batch
verify_batch
# A single member must recover using only its local disk, with no standby.
if test "$#" -eq 1; then
    query='select * from accounts order by id'
    committed='2 rows selected.
ID | BALANCE
1.000000000000000 | 75.000000000000000
2.000000000000000 | 225.000000000000000'
    pending='2 rows selected.
ID | BALANCE
1.000000000000000 | 0.000000000000000
99.000000000000000 | 300.000000000000000'
    recovered='3 rows selected.
ID | BALANCE
1.000000000000000 | 75.000000000000000
2.000000000000000 | 225.000000000000000
3.000000000000000 | 50.000000000000000'

    sql >"$dir/commits.log" <<'SQL'
create table accounts(id int primary key, balance int)
begin
insert into accounts values(1,100),(2,200)
commit
begin
update accounts set balance=75 where id=1
update accounts set balance=225 where id=2
commit
SQL
    cat "$dir/commits.log"
    test "$(grep -xc 'Commit' "$dir/commits.log")" = 2
    head_before=$(echo STATUS | sql)
    # Keep stdin open until the server dies. Closing earlier would test
    # normal disconnect rollback instead of process crash recovery.
    mkfifo "$dir/input"
    timeout 90 target/release/tenuma --connect "$cluster" <"$dir/input" >"$dir/replies" &
    client=$!
    exec 3>"$dir/input"
    printf '%s\n' 'begin' 'update accounts set balance=0 where id=1' \
        'delete from accounts where id=2' 'insert into accounts values(99,300)' \
        "$query" STATUS >&3
    timeout 15 sh -c 'until grep -q "^PRIMARY " "$1"; do sleep 0.1; done' sh "$dir/replies"
    cat "$dir/replies"
    test "$(cat "$dir/replies")" = "Begin
1 row updated
1 row deleted
1 row inserted
$pending

$head_before"
    test "$(echo "$query" | sql)" = "$committed"
    kill_member "$first"
    exec 3>&-
    wait "$client"
    client=''
    timeout 30 docker start "$first" >/dev/null
    primary 0
    verify_masks "$first" "$1"
    test "$(echo STATUS | sql)" = "$head_before"
    verify_batch
    echo "$query" | sql >"$dir/restart.log"
    cat "$dir/restart.log"
    test "$(cat "$dir/restart.log")" = "$committed"

    # Kill again as soon as the next explicit commit returns.
    reply=$(printf '%s\n' 'begin' 'insert into accounts values(3,50)' 'commit' | sql)
    test "$reply" = 'Begin
1 row inserted
Commit'
    kill_member "$first"
    timeout 30 docker start "$first" >/dev/null
    primary 0
    verify_masks "$first" "$1"
    echo "$query" | sql >"$dir/second-restart.log"
    cat "$dir/second-restart.log"
    test "$(cat "$dir/second-restart.log")" = "$recovered"
    verify_batch
    echo 'PASS single-node recovery, open transaction discarded and acknowledged commits retained'
    exit 0
fi
second=$(launch 1 "$2")
verify_masks "$second" "$2"
sql <<'SQL'
create table t(id int primary key)
begin
insert into t values(1)
insert into t values(2)
commit
SQL
caught_up "$second" 1
# Hold a real session open while a second client checks isolation.
mkfifo "$dir/input"
timeout 90 target/release/tenuma --connect "$cluster" <"$dir/input" >"$dir/replies" &
client=$!
exec 3>"$dir/input"
printf 'begin\ninsert into t values(99)\n' >&3
timeout 15 sh -c 'until grep -q "1 row inserted" "$1"; do sleep 0.1; done' sh "$dir/replies"
cat "$dir/replies"
two='2 rows selected.
ID
1.000000000000000
2.000000000000000'
three='3 rows selected.
ID
1.000000000000000
2.000000000000000
3.000000000000000'
expect_rows "$two"
kill_member "$first"
exec 3>&-
wait "$client"
client=''
primary 1
expect_rows "$two"
# A failed transaction must not leak its first write on the new primary.
sql >"$dir/constraint.log" <<'SQL'
begin
insert into t values(55)
insert into t values(1)
commit
rollback
SQL
grep -x '1 row inserted' "$dir/constraint.log"
grep '^ORA-00001:' "$dir/constraint.log"
grep '^ORA-02091:' "$dir/constraint.log"
grep -x 'Rollback' "$dir/constraint.log"
expect_rows "$two"
timeout 30 docker start "$first" >/dev/null
verify_masks "$first" "$1"
echo 'insert into t values(3)' | sql
caught_up "$first" 0
kill_member "$second"
primary 0
expect_rows "$three"
kill_member "$first"
timeout 30 docker start "$second" >/dev/null
primary 1
expect_rows "$three"
echo 'PASS HA active kill, standby promotion, rejoin, failback and cold recovery'
