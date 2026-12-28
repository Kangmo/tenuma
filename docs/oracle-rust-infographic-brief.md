# Oracle Rust infographic brief

Five landscape pages for database engineers and technical evaluators. Show SQL throughput in requests per second and analytical time in milliseconds. Label benchmark and failure-test scope on the page where each result appears.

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

## Page 4 · TPC-H-style analytical latency

Use the 28 December 2026 analytical smoke run.

**Headline:** Five resident analytical queries total 8.097 ms

**Copy:** The analytical harness loads a small synthetic dataset with 13,027 LINEITEM rows, warms up, then records three query runs. Show the individual medians and the sum of those medians.

| Query | Work | Median ms |
|---|---|---:|
| Q1 | Pricing summary | 2.789 |
| Q5 | Local supplier volumes | 2.768 |
| Q6 | Revenue | 0.413 |
| Q12 | Shipping modes | 0.945 |
| Q22 | Volumes by region | 1.181 |

**Hero visual:** Draw one bar per query on a shared millisecond axis. Give the 8.097 ms aggregate its own label. The displayed query medians are rounded independently. Their sum can differ by 0.001 ms from the reported aggregate.

**Chart footnote:** Adapted queries on a small resident fixture. The total excludes load and warm-up. This is a local analytical smoke measurement.

Sources [benchmark ledger](../oracle-rust-benchmarks.md#standalone-restart-and-key-binding-2026-12-28), [analytical harness](../src/bin/tpch.rs).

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
