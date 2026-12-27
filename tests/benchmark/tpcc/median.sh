#!/usr/bin/env bash
set -euo pipefail
# Compute total throughput for each sample before taking medians.
rounds=$(awk '$1=="sql-text" {n++} END{print n+0}' "$1")
if ((rounds % 2 == 0)); then echo 'expected odd number of paired rounds' >&2; exit 1; fi
for name in c-scan-{1,2,4} c-indexed-{1,2,4} sql-text sql-parsed sql-batch-{1,2,4}; do
    printf '%-14s' "$name"
    for field in prepare_ns elapsed_ns ops_s total_ops_s; do
        awk -v mode="$name" -v field="$field" '$1==mode {
            for(i=2;i<=NF;i++){split($i,p,"="); value[p[1]]=p[2]}
            if(field=="total_ops_s") printf "%.2f\n",600*1e9/(value["prepare_ns"]+value["elapsed_ns"])
            else print value[field]
            delete value
        }' "$1" | sort -n |
            awk -v key="$field" -v count="$rounds" '{a[NR]=$1} END{
                if(NR!=count) exit 1
                printf " %s=%s", key, a[(NR+1)/2]
            }'
    done
    echo
done
