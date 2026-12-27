#!/usr/bin/env bash
# Run in a disposable trace directory after building the optimized C control.
set -euo pipefail
binary=${1:-./reference}
symbols=$(nm -u "$binary")
if grep -Eq 'pthread_mutex_(lock|unlock)' <<<"$symbols"; then
    echo "payment path still requires a pthread mutex" >&2
    exit 1
fi
# Cover non-divisors and workers that own no district. C stores cents.
expected=$(awk '
    NR==2 {base=$NF}
    FILENAME=="requests" && $1=="P" {sum+=$4}
    END {printf "%.0f\n", base+sum}
' initial.tsv requests)
for n in {1..16}; do
    timeout 15 "$binary" indexed "$n" >"workers-$n.log"
    test "$(awk 'NR==2 {print $NF}' final.actual)" = "$expected"
    cmp reads.expected reads.actual
    cmp final.expected final.actual
done
