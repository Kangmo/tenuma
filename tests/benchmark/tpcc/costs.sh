#!/usr/bin/env bash
# Run from the repository root after check.sh. Keep all samples and raw traces.
set -euo pipefail
src=$PWD/tests/benchmark/tpcc
trace=$(realpath "${1:?expected trace directory}")
dir=$(mktemp -d "$PWD/work/resident/costs.XXXXXXXX")
export TMPDIR="$dir"
unset ORACLE_SQL_TRACE ORACLE_PLSQL_TRACE
echo "Cost directory $dir"
deps=$PWD/target/release/deps
libs=("$deps"/liblibc-*.rlib)
for mode in plain meter; do
    flags=()
    if [[ $mode == meter ]]; then flags+=(--cfg count_alloc); fi
    timeout 90 rustc --edition=2021 -O --cfg cost_probe "${flags[@]}" "$src/replay.rs" \
        -o "$dir/$mode" -L dependency="$deps" --extern libc="${libs[0]}" \
        --extern "oracle_rust=$PWD/target/release/liboracle_rust.rlib"
done

# Count syscall entries once, ignoring resumed lines, markers and setup.
# Separate executable publications from heap and stack protection changes.
calls() {
    awk '
    /write\(2, "BEGIN / {
        phase=$4; size=$5; total=0; delete by_name; next
    }
    /write\(2, "END\\n"/ && phase {
        printf "CALLS %s %s total=%d",phase,size,total
        for (name in by_name) printf " %s=%d", name, by_name[name]
        print ""
        phase=""
        next
    }
    phase && $2 ~ /^[[:alnum:]_]+\(/ {
        split($2, fields, "(")
        name = fields[1]
        if (name == "mprotect" && /PROT_EXEC/) name = "publish"
        by_name[name]++
        total++
    }
    END { if (phase) exit 1 }' "$1"
}

cd "$trace"
for case in batch-1 batch-4 rows; do
    cpus=${CPU:-2}
    if [[ $case == batch-4 ]]; then cpus=${QUAD:-2-5}; fi
    echo "CASE $case"
    for ((i=0; i<${ROUNDS:-5}; i++)); do
        timeout 30 taskset -c "$cpus" "$dir/plain" "$case" > "$dir/$case.$i" 2>&1
        grep '^COST ' "$dir/$case.$i"
    done
    timeout 30 taskset -c "$cpus" "$dir/meter" "$case" > "$dir/$case.meter" 2>&1
    grep '^COST ' "$dir/$case.meter"
    timeout 60 taskset -c "$cpus" strace -qq -f -s 96 -o "$dir/$case.trace" \
        "$dir/plain" "$case" > "$dir/$case.traced" 2>&1
    calls "$dir/$case.trace"
done | tee "$dir/report"
bash "$src/check-costs.sh" "$dir/report"
