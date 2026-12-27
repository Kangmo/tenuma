#!/usr/bin/env bash
# Run from the repository root after check.sh. Keep the trace immutable.
set -euo pipefail
export ORACLE_COMMIT_TRACE
ORACLE_COMMIT_TRACE=$(realpath "${1:?expected verified trace directory}")
test -s "$ORACLE_COMMIT_TRACE/transactions.tsv"
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-2}
timeout 240 cargo test --release --locked --test failover \
    commits::durable_warehouse -- --exact --ignored --nocapture
