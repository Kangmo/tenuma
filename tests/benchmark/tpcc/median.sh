#!/usr/bin/env bash
# Accept only matched worker-inclusive C and already-prepared SQL samples.
set -euo pipefail
samples=${1:?expected measure.sh output}
rounds=$(awk '$1=="sql-prepared-1" {n++} END{print n+0}' "$samples")
if ((rounds % 2 == 0)); then echo 'expected odd number of paired rounds' >&2; exit 1; fi
if grep -Eq '^sql-(text|parsed|batch)' "$samples"; then
    echo 'unprepared SQL samples in comparison' >&2
    exit 1
fi
for name in c-scan-{1,2,4} c-indexed-{1,2,4} sql-prepared-{1,2,4}; do
    printf '%-16s' "$name"
    fields=(prepare_ns elapsed_ns ops_s)
    if [[ $name == c-* ]]; then fields+=(loop_ns); fi
    for field in "${fields[@]}"; do
        awk -v mode="$name" -v field="$field" '$1==mode {
            for(i=2;i<=NF;i++){split($i,p,"="); value[p[1]]=p[2]}
            if (value[field]+0 <= 0 || value["loop_ns"]+0 > value["elapsed_ns"]+0) exit 1
            print value[field]
            delete value
        }' "$samples" | sort -n |
            awk -v key="$field" -v count="$rounds" '{a[NR]=$1} END{
                if(NR!=count) exit 1
                printf " %s=%s", key, a[(NR+1)/2]
            }'
    done
    echo
done
