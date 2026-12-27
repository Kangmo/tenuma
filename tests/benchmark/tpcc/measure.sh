#!/usr/bin/env bash
# The first argument is a previously verified trace directory. Alternate
# engine order. Every measured process reloads a fresh database.
set -euo pipefail
cd "${1:?expected trace directory}"
one=${CPU:-2}
two=${PAIR:-2,3}
four=${QUAD:-2-5}
run_c() {
    local set=$one
    if [[ $2 == 2 ]]; then set=$two; fi
    if [[ $2 == 4 ]]; then set=$four; fi
    timeout 15 taskset -c "$set" ./reference "$1" "$2"
    cmp reads.expected reads.actual
    cmp final.expected final.actual
}
run_sql() {
    timeout 15 taskset -c "${2:-$one}" "./${REPLAY:-replay}" "$1"
}
for ((i=0; i<${ROUNDS:-11}; ++i)); do
    if ((i % 2)); then
        run_sql batch-4 "$four"
        run_sql batch-2 "$two"
        run_sql batch-1
        run_sql parsed
        run_sql text
        for n in 4 2 1; do run_c indexed "$n"; run_c scan "$n"; done
    else
        for n in 1 2 4; do run_c scan "$n"; run_c indexed "$n"; done
        run_sql text
        run_sql parsed
        run_sql batch-1
        run_sql batch-2 "$two"
        run_sql batch-4 "$four"
    fi
done
