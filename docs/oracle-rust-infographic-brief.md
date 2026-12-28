# Oracle Rust infographic brief

Five landscape pages for database engineers and technical evaluators. Show SQL throughput in requests per second and analytical throughput in verified queries per second. Label benchmark and failure-test scope on the page where each result appears.

## Page 1 · A database built around resident data

**Headline:** Oracle Rust keeps the working set in memory

**Copy:** A Rust database with a native x86-64 execution engine for supported SQL and PL/SQL. Prepare queries before execution. Run independent batch work on parallel workers. Pin CPUs and future allocations to a Linux NUMA node.

**Hero visual:** Draw a flow from SQL and PL/SQL through preparation and native execution to resident tables. Branch from the tables to a local snapshot and to the HA service. Make persistence paths secondary to the memory path.

| Capability | Advantage to show |
|---|---|
| In-memory tables and operators | Eligible scans and lookups work directly on resident data |
| Native code generation | SQL kernels and PL/SQL control flow compile to machine code |
| Versioned snapshots | Transactions can share unchanged tables |
| NUMA placement | Linux can bind execution and future allocations to a selected node |

Sources [design and operating modes](../README.md), [SQL coverage](../oracle-rust-sql-gaps.md), [PL/SQL coverage](../oracle-rust-plsql-gaps.md).

## Page 2 · Less work on the hot path

**Headline:** Scan, filter and project with fewer copies

**Copy:** Reuse bound column positions and temporary indexes. Stream eligible projections into reusable output buffers. Send borrowed reply spans with gathered writes or consume large local replies through a shared mapping. The shared mapping still takes one server-side copy.

**Hero visual:** Use four linked steps labeled Prepared plan, Versioned lookup, Direct projection and Reusable replies. Under the chain, draw a small before-and-after comparison for an isolated warehouse update.

| Allocation probe | Earlier build | Optimized build |
|---|---:|---:|
| Isolated keyed warehouse fixture | 912 | 12 |
| Whole prepared trace, one worker | 1,744 | 844 |

These probes measure allocator calls over their respective fixtures. The counts use different scopes.

Source [optimization history and measurement notes](../oracle-rust-engineering-history.md).

## Page 3 · TPC-C-style warehouse throughput

Use the 28 December 2026 baseline from the prepared comparison.

**Headline:** Four prepared workers execute about 710,000 warehouse requests/s

**Copy:** Each local trace starts from the same nine tables and runs 600 mixed requests across New Order, Payment, Order Status, Delivery and Stock Level. SQL is fully prepared before timing. The Clang reference uses pthreads, -O3, native CPU tuning, full LLVM LTO and profile feedback.

**Hero visual:** Draw horizontal grouped bars starting at zero. Use green for prepared SQL, a muted color for scan C and violet for indexed C. Show both traces on the same axis.

| Trace | Prepared SQL | Scan C | Indexed C |
|---|---:|---:|---:|
| A | 707,095 | 336,267 | 992,713 |
| B | 711,302 | 331,584 | 952,847 |

**Chart footnote:** Median requests/s across 15 runs per result on CPUs 44–47. The SQL timer includes worker launch, native operations and text reply formatting. C uses typed results. Both exclude durable publication. This local adaptation reports mixed requests/s. Official TPC-C scores use tpmC.

Sources [prepared comparison](../oracle-rust-benchmarks.md#standalone-restart-and-key-binding-2026-12-28), [19 SQL shapes](../tests/benchmark/tpcc/warehouse-sql.md).

## Page 4 · TPC-H scale factor 1

**Headline:** 0 of 22 generated TPC-H queries validated

**Copy:** Oracle Rust attempted all 22 QGEN queries on the SF1 DBGEN dataset with 8,661,245 resident rows across eight tables. LINEITEM accounted for 6,001,215 rows. Each answer had to match the kit’s reference result before throughput measurement.

| Query | Generated SQL outcome | Verified queries/s |
|---|---|---:|
| Q1 | SQL error | — |
| Q2 | Memory limit | — |
| Q3 | Memory limit | — |
| Q4 | SQL error | — |
| Q5 | SQL error | — |
| Q6 | SQL error | — |
| Q7 | Memory limit | — |
| Q8 | Memory limit | — |
| Q9 | Memory limit | — |
| Q10 | SQL error | — |
| Q11 | Memory limit | — |
| Q12 | SQL error | — |
| Q13 | SQL error | — |
| Q14 | SQL error | — |
| Q15 | SQL error | — |
| Q16 | Memory limit | — |
| Q17 | Memory limit | — |
| Q18 | Timed out | — |
| Q19 | Memory limit | — |
| Q20 | SQL error | — |
| Q21 | Memory limit | — |
| Q22 | SQL error | — |

**Hero visual:** Show a 22-cell grid with each query’s outcome. Show counts for SQL errors, memory limits and timeouts. Use a dash for unavailable rates.

**Follow-up result:** Throughput unavailable after 14 additional attempts with permitted syntax or approved variants.

**Chart footnote:** One pinned CPU, 18 GiB worker virtual-memory limit and an 18-second first-result deadline. Local query validation only. Comparison with official TPC Benchmark Results is invalid.

Sources [full SF1 run and follow-up attempts](oracle-rust-tpch-sf1-2026-12-28.md), [TPC-H specification](https://www.tpc.org/tpc_documents_current_versions/pdf/tpc-h_v3.0.1.pdf).

## Page 5 · Commit and recover

**Headline:** Docker kill tests preserve acknowledged commits

**Copy:** HA publishes complete generations to checksummed replicas under a fenced writer. In the physical node-0 kill test, the restarted member recovered the acknowledged warehouse total of 125 and discarded the open update to 130.

**Hero visual:** Draw an active container and a standby container on separate virtual NUMA nodes. Mark the active container as killed and show the standby opening the committed generation. Connect both to shared storage.

| Evidence | Result |
|---|---|
| Independent durable HA requests | 39.72–42.01 requests/s over six trials |
| Two-node guest | Rerun verified separate CPU and memory masks for nodes 0 and 1, promotion, rejoin, failback and cold recovery |
| Physical multi-node run | Host reports node 0 only. Preflight rejected node 1 before container startup |
| Standalone file publication | Passed process kill, four injected publication errors and ext4 guest power cuts around open and acknowledged transactions. |

**Chart footnote:** Each durable trial ran 400 separately committed writes and 200 reads. That timer includes client and publication costs. HA coverage here uses one host and shared storage.

Sources [durable request results](../oracle-rust-benchmarks.md#requests-with-individual-ha-commits), [recovery evidence](../oracle-rust-engineering-history.md#current-verification-and-retention).
