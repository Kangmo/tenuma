#!/bin/busybox sh
# Run only as PID 1 in the disposable test initramfs.
test "$$" -eq 1 && test -f /oracle-power-guest || exit 2
set -eu
export PATH=/bin
/bin/busybox --install -s /bin
mount -t proc proc /proc
mount -t sysfs sysfs /sys
mount -t devtmpfs devtmpfs /dev
exec </dev/console >/dev/console 2>&1
trap 'cat /server.log 2>/dev/null || :; echo GUEST_FAILURE; sleep 120' EXIT
phase=$(sed 's/.*oracle_phase=\([a-z]*\).*/\1/' /proc/cmdline)
mount -t ext4 -o commit=600 /dev/vda /disk
root=/disk/db
if test "$phase" = open; then
    mkdir "$root"
else
    test -s "$root/CURRENT"
fi
# A leftover test barrier is outside the published state.
if test -p "$root/CURRENT.next"; then rm "$root/CURRENT.next"; fi
/tenuma --ha "$root" --member 0 >/server.log 2>&1 &
server=$!
sql() { timeout 12 /tenuma --connect "$root"; }
status() { echo STATUS | sql; }
for attempt in $(seq 1 160); do
    kill -0 "$server"
    if test -S "$root/primary.sock" && status >/dev/null 2>&1; then break; fi
    sleep 0.05
done
check() {
    actual=$(status)
    echo "Expected generation=$1, got $actual"
    test "$actual" = "PRIMARY member=0 generation=$1"
    balances=$(echo 'select id,balance from accounts order by id' | sql)
    echo "$balances"
    test "$balances" = "2 rows selected.
ID | BALANCE
1.000000000000000 | $2.000000000000000
2.000000000000000 | $3.000000000000000"
    entries=$(echo 'select id from ledger order by id' | sql)
    echo "$entries"
    expected="$4 rows selected.
ID"
    for id in $(seq 1 "$4"); do
        expected="$expected
$id.000000000000000"
    done
    test "$entries" = "$expected"
    echo "VERIFIED generation=$1 balances=$2,$3 ledger=$4"
}
transfer() {
    printf '%s\n' begin "update accounts set balance=$1 where id=1" \
        "update accounts set balance=$2 where id=2" "insert into ledger values($3,null)" commit
}
acknowledge() {
    reply=$(transfer "$@" | sql)
    test "$reply" = 'Begin
1 row updated
1 row updated
1 row inserted
Commit'
}
# A write-only FIFO open blocks after file and required directory syncs,
# before writing or renaming the staging manifest.
block_before_publish() {
    mkfifo "$root/CURRENT.next"
    transfer "$@" | sql >/pending &
    client=$!
    for attempt in $(seq 1 160); do
        if grep -qx wait_for_partner /proc/"$server"/task/*/wchan 2>/dev/null; then break; fi
        sleep 0.05
    done
    grep -qx wait_for_partner /proc/"$server"/task/*/wchan
    kill -0 "$client"
    test "$(cat /pending)" = 'Begin
1 row updated
1 row updated
1 row inserted'
    echo 'BLOCKED before manifest publication'
}
case "$phase" in
    open)
        padding=$(head -c 40000 /dev/zero | tr '\000' x)
        sql >/setup <<SQL
begin
create table accounts(id int primary key,balance int)
create table ledger(id int primary key,padding varchar2(50000))
insert into accounts values(1,100),(2,200)
insert into ledger values(1,'$padding')
commit
SQL
        grep -qx Commit /setup
        check 2 100 200 1
        mkfifo /input
        /tenuma --connect "$root" </input >/private &
        client=$!
        exec 3>/input
        printf '%s\n' begin 'update accounts set balance=0 where id=1' \
            'delete from accounts where id=2' 'insert into accounts values(99,300)' \
            'insert into ledger values(2,null)' 'select id,balance from accounts order by id' STATUS >&3
        timeout 10 sh -c 'until grep -q "^PRIMARY " /private; do sleep 0.05; done'
        cat /private
        test "$(cat /private)" = 'Begin
1 row updated
1 row deleted
1 row inserted
1 row inserted
2 rows selected.
ID | BALANCE
1.000000000000000 | 0.000000000000000
99.000000000000000 | 300.000000000000000

PRIMARY member=0 generation=2'
        check 2 100 200 1
        kill -0 "$client"
        ;;
    staging)
        check 2 100 200 1
        acknowledge 75 225 2
        check 3 75 225 2
        test -s "$root/copy0/append-1.0"
        block_before_publish 25 275 3
        test -s "$root/copy1/append-1.1"
        ;;
    acknowledged)
        check 3 75 225 2
        acknowledge 80 220 3
        ;;
    recovered)
        check 4 80 220 3
        # Establish the directory state after restart, then reuse slots.
        acknowledge 70 230 4
        acknowledge 60 240 5
        check 6 60 240 5
        block_before_publish 50 250 6
        ;;
    reused)
        check 6 60 240 5
        acknowledge 55 245 6
        acknowledge 45 255 7
        ;;
    final)
        check 8 45 255 7
        ;;
    *) exit 2;;
esac
echo "POWER_MARK $phase"
# Keep connections and transactions alive until the host cuts guest power.
sleep 120
exit 1
