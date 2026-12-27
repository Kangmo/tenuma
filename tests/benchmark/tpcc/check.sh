#!/usr/bin/env bash
# Run from the repository root. Always use a new, disposable dataset.
set -euo pipefail
root=$PWD
src=$root/tests/benchmark/tpcc
mkdir -p work/resident
dir=$(mktemp -d "$root/work/resident/tpcc.XXXXXXXX")
echo "Trace directory $dir"
export TMPDIR="$dir"
lib=${LIB:-$root/target/release/liboracle_rust.rlib}
build() {
    rustc --edition=2021 -O "$1" -o "$dir/$2" -L dependency="$root/target/release/deps" \
        --extern "oracle_rust=$lib"
}
build "$src/export.rs" export
"$dir/export" "$dir/driver.rs"
build "$dir/driver.rs" driver
build "$src/replay.rs" replay
cd "$dir"
timeout 30 ./driver >driver.log
grep '600/600 succeeded' driver.log >/dev/null
test "$(wc -l < requests)" = 600
if [[ -z ${TPCC_SEED+x} ]]; then
    test "$(wc -l < reads.expected)" = 2551
    test "$(wc -l < workload.sql)" = 4851
fi
test "$(grep -c '^SELECT ' workload.sql)" = "$(wc -l < reads.expected)"
test "$(grep -Ec '^(INSERT|UPDATE) ' workload.sql)" = 2300
timeout 30 ./replay export
for mode in text parsed batch-1 batch-2 batch-4; do
    timeout 30 ./replay "$mode"
done
test "$(wc -l < transactions.tsv)" = 600
read -r sql_bytes reply_bytes < <(tail -1 transactions.tsv)
test "$sql_bytes" = "$(wc -c < workload.sql)"
test "$reply_bytes" = "$(wc -c < replies.expected)"
for file in reads.expected final.expected workload.sql replies.expected; do
    mv "$file" "$file.good"
    tail -n +2 "$file.good" > "$file"
    if timeout 30 ./replay batch-1 >"$file.log" 2>&1; then
        echo "accepted truncated $file" >&2
        exit 1
    fi
    grep -q mismatch "$file.log"
    mv "$file.good" "$file"
done
# A wrong successful mutation must also be observable even at the same count.
mv workload.sql workload.sql.good
sed '0,/c_payment_cnt + 1/s//c_payment_cnt + 2/' workload.sql.good > workload.sql
if timeout 30 ./replay batch-4 >mutation.log 2>&1; then
    echo "accepted wrong update" >&2
    exit 1
fi
grep -q 'final.expected mismatch' mutation.log
mv workload.sql.good workload.sql
