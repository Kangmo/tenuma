#!/usr/bin/env bash
# Run after check.sh, passing its new trace directory.
set -euo pipefail
src=$PWD/tests/benchmark/tpcc
cd "${1:?expected trace directory}"
export TMPDIR=$PWD
flags=(-std=c17 -Wall -Wextra -Werror -pthread "$src/input.c" "$src/reference.c")
verify() {
    timeout 15 "$@"
    cmp reads.expected reads.actual
    cmp final.expected final.actual
}
# Full LLVM optimization plus profile feedback from both verified modes.
# Use atomic instrumentation counters for the multi-worker training run.
opt=(-O3 -DNDEBUG -march=native -mtune=native -flto=full)
clang --version >compiler.log
llvm-profdata --version >>compiler.log
clang "${opt[@]}" -fprofile-instr-generate -fprofile-update=atomic "${flags[@]}" -o training
for method in scan indexed; do
    LLVM_PROFILE_FILE="$method.profraw" verify ./training "$method" 4 >"$method.training.log"
done
llvm-profdata merge -o reference.profdata scan.profraw indexed.profraw
llvm-profdata show reference.profdata >>compiler.log
build=(clang "${opt[@]}" -fprofile-instr-use=reference.profdata "${flags[@]}" -o reference)
printf '%q ' "${build[@]}" >>compiler.log
echo >>compiler.log
"${build[@]}" -v 2>>compiler.log || { tail -20 compiler.log >&2; exit 1; }
grep -q 'clang version' compiler.log
grep -q 'flto=full' compiler.log
grep -q 'profile-instr-use=' compiler.log
for method in scan indexed; do
    for workers in 1 2 4; do
        verify ./reference "$method" "$workers"
    done
done
bash "$src/check-workers.sh" ./reference
bash "$src/check-stock.sh"
if timeout 15 ./reference indexed 0 2>workers.log; then exit 1; fi
grep -q "outside fixture bounds" workers.log
mkdir -p malformed
cp initial.tsv malformed/
sed '1s/^N [0-9]*/N 0/' requests >malformed/requests
if (cd malformed && timeout 15 ../reference indexed 4 2>district.log); then exit 1; fi
grep -q "outside fixture bounds" malformed/district.log
clang -g -O1 -fno-omit-frame-pointer -fsanitize=address,undefined -fno-sanitize-recover=all \
    "${flags[@]}" -o sanitized
for method in scan indexed; do
    verify ./sanitized "$method" 4
done
# A valid but changed payment must alter the final database.
awk '$1=="P" && !changed { $4=($4==100 ? 101 : $4-1); changed=1 } {print}' requests > malformed/requests
(cd malformed && timeout 15 ../reference indexed 4)
if cmp -s final.expected malformed/final.actual; then exit 1; fi
