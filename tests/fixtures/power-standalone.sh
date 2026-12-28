#!/bin/busybox sh
# Boot only as init in the disposable power-loss test guest.
test "$$" -eq 1 && test -f /oracle-power-guest || exit 2
set -eu
export PATH=/bin
/bin/busybox --install -s /bin
mount -t proc proc /proc
mount -t devtmpfs devtmpfs /dev
exec </dev/console >/dev/console 2>&1
trap 'cat /reply /private 2>/dev/null || :; echo GUEST_FAILURE; sleep 120' EXIT
phase=$(sed 's/.*oracle_phase=\([a-z]*\).*/\1/' /proc/cmdline)
mount -t ext4 -o commit=600 /dev/vda /disk
root=/disk/db/local

sql() { /oracle --sql --numa off -d "$root"; }

expect_balance() {
    reply=$(echo 'select total from account' | sql)
    test "$reply" = "1 rows selected.
TOTAL
$1.000000000000000"
    echo "VERIFIED committed balance=$1"
}

case "$phase" in
    open)
        sql >/reply <<'SQL'
begin
create table account(id int primary key,total int)
insert into account values(1,125)
commit
SQL
        grep -qx Commit /reply
        expect_balance 125
        mkfifo /input
        sql </input >/private &
        writer=$!
        exec 3>/input
        printf '%s\n' begin 'update account set total=130' 'select total from account' >&3
        timeout 8 sh -c 'until grep -qx "130.000000000000000" /private; do sleep 0.05; done'
        kill -0 "$writer"
        ;;
    staging)
        expect_balance 125
        # Leave a synced partial fixture to exercise orphan staging on reboot.
        printf '%s' '{"ACCOUNT":' | dd of="$root/db.json.next" conv=fsync status=none
        sync -f "$root"
        ;;
    acknowledged)
        test -s "$root/db.json.next"
        expect_balance 125
        printf '%s\n' begin 'update account set total=150' commit | sql >/reply
        grep -qx Commit /reply
        test ! -e "$root/db.json.next"
        ;;
    final)
        expect_balance 150
        test ! -e "$root/db.json.next"
        ;;
    *) exit 2;;
esac
echo "POWER_MARK $phase"
sleep 120
exit 1
