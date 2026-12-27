#!/bin/sh
# Usage: IMAGE=<local image> sh tests/docker-numa.sh NODE:CPULIST [...]
# Run at the repository root after cargo build --release --bin oracle.
set -eu
: "${IMAGE:?set IMAGE to an existing local image without declared volumes}"
test "$#" -gt 0 || { echo 'Specify at least one NODE:CPULIST' >&2; exit 2; }
mkdir -p work/resident
dir=$(mktemp -d "$PWD/work/resident/docker-numa.XXXXXX")
mkdir "$dir/sync" "$dir/probe" "$dir/probe/lib"
cp tests/numa-container.sh "$dir/probe/check"
cp /bin/busybox "$dir/probe/busybox"
cp target/release/oracle "$dir/probe/oracle"
cp -L /lib64/ld-linux-x86-64.so.2 "$dir/probe/loader"
# Only stage the application's linked libraries. The base image supplies no code.
/lib64/ld-linux-x86-64.so.2 --list target/release/oracle >"$dir/libraries"
for library in $(awk '/=> \// {print $3}' "$dir/libraries"); do
    cp -L "$library" "$dir/probe/lib/"
done
nodes=' '
for pair do
    node=${pair%%:*}
    cpus=${pair#*:}
    case "$node" in ''|*[!0-9]*) echo "Invalid node $node" >&2; exit 2;; esac
    case "$nodes" in *" $node "*) echo "Repeated node $node" >&2; exit 2;; esac
    test "$node" != "$pair" && test -n "$cpus" || exit 2
    test -r "/sys/devices/system/node/node$node/cpulist" || { echo "Unavailable node $node" >&2; exit 2; }
    # Reject CPU lists spanning another node before creating any container.
    last_cpu=$(sed 's/.*[-,]//' /sys/devices/system/cpu/possible)
    for cpu in $(printf '%s\n' "$cpus" | awk -F, -v max="$last_cpu" '{for (i=1;i<=NF;i++) {
        if ($i !~ /^[0-9]+(-[0-9]+)?$/) {print "invalid";exit}
        count=split($i,range,"-")
        end=(count==1 ? range[1] : range[2])
        if (end+0 < range[1]+0 || end+0 > max+0) {print "invalid";exit}
        for (j=range[1]+0;j<=end+0;j++) print j
    }}'); do
        test -d "/sys/devices/system/cpu/cpu$cpu/node$node" || { echo "CPU $cpu is not on node $node" >&2; exit 2; }
    done
    nodes="$nodes$node "
done
echo "Docker NUMA evidence in $dir"
pids=''
for pair do
    node=${pair%%:*}
    cpus=${pair#*:}
    timeout 60 docker run --rm --pull never --network none --read-only \
        --cap-drop ALL --security-opt no-new-privileges --pids-limit 32 \
        --user "$(id -u):$(id -g)" --memory 256m --memory-swap 256m \
        --cpuset-cpus "$cpus" --cpuset-mems "$node" \
        --mount "type=bind,src=$dir/probe,dst=/probe,readonly" \
        --mount "type=bind,src=$dir/sync,dst=/sync" \
        --tmpfs /state:rw,nosuid,nodev,noexec,mode=1777,size=8m \
        --entrypoint /probe/busybox "$IMAGE" sh /probe/check "$node" "$cpus" "$nodes" \
        >"$dir/node-$node.log" 2>&1 &
    pids="$pids $!"
done
status=0
for pid in $pids; do wait "$pid" || status=1; done
for log in "$dir"/node-*.log; do
    cat "$log"
    grep -q '^PASS ' "$log" || status=1
done
exit "$status"
