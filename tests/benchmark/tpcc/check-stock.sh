#!/usr/bin/env bash
# Run in the verified trace directory. The instrumented executable is
# separate from all timing runs, and the boundary data stay in a subdir.
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)
clang -std=c17 -O3 -march=native -mtune=native -flto=full -Wall -Wextra -Werror \
    -pthread "$src/input.c" "$src/check-stock.c" -o count-stock
for workers in 1 4 16; do
    timeout 15 ./count-stock indexed "$workers"
    cmp reads.expected reads.actual
    cmp final.expected final.actual
done

mkdir -p stock-boundaries
# Change only items that New Order will never decrement. Values are
# hundredths, including the exact thresholds and their immediate neighbors.
awk -F '\t' '
    BEGIN {
        OFS="\t"
        count=split("-1 0 1999 2000 2001 3499 3500 3501 4999 5000 5001", edges, " ")
    }
    NR==FNR {
        field_count=split($0, fields, " ")
        if (fields[1]=="N") for (i=5; i<=field_count; i+=2) used[fields[i]]=1
        next
    }
    $1=="STOCK" {remaining=$2; print; next}
    remaining>0 {
        --remaining
        if (!used[$1/100] && assigned < count) $3=edges[++assigned]
    }
    {print}
    END {if (assigned!=count) exit 1}
' requests initial.tsv > stock-boundaries/initial.tsv
# Exercise the entire legal threshold range in ascending order, repeatedly.
awk '$1=="L" {$3=20+(n++ % 31)} {print}' requests >stock-boundaries/requests
(
    cd stock-boundaries
    timeout 15 ../reference scan 1
    cp reads.actual reads.scan
    cp final.actual final.scan
    for workers in 1 4 16; do
        timeout 15 ../reference indexed "$workers"
        cmp reads.scan reads.actual
        cmp final.scan final.actual
    done
    cp requests valid
    for outside in 19 51; do
        awk -v limit="$outside" '$1=="L" {$3=limit} {print}' valid >requests
        if timeout 15 ../reference indexed 4 2>invalid.log; then exit 1; fi
        grep -q "outside fixture bounds" invalid.log
    done
)
