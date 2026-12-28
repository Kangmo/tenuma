#!/bin/sh
# Runs as the disposable test container's entry point using static BusyBox.
set -eu
node=$1
cpus=$2
nodes=$3
bb=/probe/busybox
cd /state
$bb mkfifo input results
oracle() {
    /probe/loader --library-path /probe/lib /probe/tenuma --memory --sql --numa "$1"
}
# Keep the process live while inspecting its kernel page accounting.
/probe/loader --library-path /probe/lib /probe/tenuma --memory --sql --numa auto <input >results &
pid=$!
exec 3>input
exec 4<results
$bb awk -v n="$node" 'BEGIN {
    print "CREATE TABLE demo (label VARCHAR2(16), v VARCHAR2(1048576))"
    printf "INSERT INTO demo VALUES (\047node-%s\047,\047", n
    for (i=0; i<65536; i++) printf "0123456789abcdef"
    print "\047)"
    print "SELECT label,LENGTH(v) AS bytes FROM demo"
}' >&3
for expected in "Table DEMO created" "1 row inserted" "1 rows selected." "LABEL | BYTES" "node-$node | 1048576"; do
    read -r line <&4
    echo "$line"
    test "$line" = "$expected"
done
$bb grep 'allowed_list' "/proc/$pid/status"
test "$($bb awk '/^Mems_allowed_list:/ {print $2}' "/proc/$pid/status")" = "$node"
test "$($bb awk '/^Cpus_allowed_list:/ {print $2}' "/proc/$pid/status")" = "$cpus"
$bb awk -v n="$node" '
    / heap | anon=[0-9][0-9][0-9]/ {
        print
        for (i=1; i<=NF; i++) if ($i ~ /^N[0-9]+=/) {
            split($i, part, "=")
            if (part[1] != "N" n) exit 1
            pages += part[2]
        }
    }
    END {if (!pages) exit 1}
' "/proc/$pid/numa_maps"
# Assert simultaneous independent sessions. Only readiness files are shared.
$bb touch "/sync/ready-$node"
for other in $nodes; do
    test "$other" != "$node" || continue
    if oracle "node:$other" </dev/null >reject 2>&1; then exit 1; fi
    $bb grep "node $other unavailable" reject
    $bb timeout 25 /probe/busybox sh -c 'until test -f "$1"; do /probe/busybox sleep 0.1; done' sh "/sync/ready-$other"
done
exec 3>&-
wait "$pid"
echo "PASS node=$node cpus=$cpus"
