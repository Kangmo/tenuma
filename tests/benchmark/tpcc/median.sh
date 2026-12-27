#!/usr/bin/env bash
set -euo pipefail
# One log with an odd number of paired rounds.
for name in c-scan-{1,2,4} c-indexed-{1,2,4} sql-text sql-parsed sql-batch-{1,2,4}; do
    printf '%-14s' "$name"
    for field in prepare_ns elapsed_ns ops_s; do
        awk -v mode="$name" -v field="$field" '$1==mode {for(i=2;i<=NF;i++){
            split($i,p,"="); if(p[1]==field) print p[2]}}' "$1" | sort -n |
            awk -v key="$field" '{a[NR]=$1} END{if(NR%2==0) exit 1; printf " %s=%s", key, a[(NR+1)/2]}'
    done
    echo
done
