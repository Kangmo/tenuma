#!/bin/sh
# Usage: IMAGE=<local image> sh tests/docker-numa.sh NODE:CPULIST [...]
# Run at the repository root after cargo build --release --bin tenuma.
set -eu
. tests/docker-setup.sh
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
