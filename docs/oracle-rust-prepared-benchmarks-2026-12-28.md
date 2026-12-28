# Oracle Rust prepared warehouse and analytical rerun

**28 December 2026 KST · release d03d020 · AMD Threadripper 3990X**

The four-worker prepared warehouse replay reached **718,128 and
701,160 requests/s** on traces A and B. The indexed hand-coded Clang
control reached **986,219 and 968,797 requests/s** on the same traces.
For the five analytical queries, the sum of warmed, pre-parsed
medians was **8.872 ms** on CPU 44. The analytical
queries still require runtime binding.

[Warehouse SQL chart](../output/charts/tpc-c-queries-throughput.png) · [Analytical SQL chart](../output/charts/tpc-h-queries-throughput.png)

## TPC-C-style warehouse throughput

Each trace starts with the same nine tables as its prior replay.
The workload has 600 requests, split into 200 New Order requests and
100 each of Payment, Order Status, Delivery and Stock Level.
Trace A executes 4,851 SQL statements and B executes 4,852.
All statements bind and compile before the prepared timer starts.
Each sample reloads the fixture. Elapsed time includes partition
setup, worker launch, runtime index construction, real mutations,
reply formatting, and cleanup. It excludes fixture loading, SQL
preparation, durable publication, and remote I/O.

The scan and indexed controls use the existing verified pthread
executables for their corresponding trace. Their Clang builds used
-O3, native tuning, full LLVM LTO and profile feedback.
They return typed results and have fixture-specific logic.
Their clocks exclude C scheduling and initial index preparation.
The indexed Stock Level count preparation that depends on earlier
writes runs inside the execution interval.

The main table uses CPU 44, CPUs 44–45 or CPUs 44–47. Each result
is the median of 15 rotations per trace, worker configuration and
placement. All 720 executions checked reads and final tables.
Prepared SQL also checked every reply byte. Across both placements
the median of 180 paired SQL rate changes against the previous benchmark
release was +0.42%. This comparison alone establishes no change
attributable to the standalone publication work.

| Trace | Workers | SQL prepare ms | SQL execute ms | SQL req/s | Scan C req/s | Indexed C req/s | Indexed C / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 22.505 | 2.021 | 296,813 | 228,489 | 1,370,107 | 4.62× |
| A | 2 | 16.260 | 1.505 | 398,703 | 309,273 | 1,045,174 | 2.62× |
| A | 4 | 11.503 | 0.836 | 718,128 | 341,289 | 986,219 | 1.37× |
| B | 1 | 22.466 | 2.028 | 295,826 | 233,238 | 1,366,167 | 4.62× |
| B | 2 | 16.268 | 1.513 | 396,594 | 341,571 | 1,131,537 | 2.85× |
| B | 4 | 11.535 | 0.856 | 701,160 | 346,152 | 968,797 | 1.38× |

### Request types

These rates divide the number of requests of each type by the total
wall time of the four-worker mixed trace. They describe that mix.
Each request may contain several SQL statements. Official TPC-C
reports qualifying New Order transactions per minute under specified
conditions. [TPC-C metric definition](https://tpc.org/tpcc/faq5.asp).

| Request type | Count per trace | A requests/s | B requests/s |
|---|---:|---:|---:|
| New Order | 200 | 239,376 | 233,720 |
| Payment | 100 | 119,688 | 116,860 |
| Order Status | 100 | 119,688 | 116,860 |
| Delivery | 100 | 119,688 | 116,860 |
| Stock Level | 100 | 119,688 | 116,860 |

### Every SQL shape

The **isolated** columns measure one shape at a time over 15 measured batches per trace with a fully
prepared one-worker batch on CPU 44. The driver takes the table state
from the start of that shape's phase and retains all of its original
statement inputs in source order. Each sample starts with fresh
table versions and reuses reply buffer capacity after one warm-up.
The driver checks every reply and the final database against the
same isolated sequence executed serially. Changes by other shapes
in the same phase are absent in this test. For instance, the
isolated oldest-pending-order read has no interleaved Delivery
writes. A multi-row insert counts as one statement.

The **mixed** columns count completions of that shape per second
over the complete four-worker replay on CPUs 44–47. All 19 mixed
rates sum to 5,806,062 and 5,670,046 statements/s for traces A and B respectively,
before rounding each row.

| ID | SQL shape | Count A/B | Isolated A stmt/s | Isolated B stmt/s | Mixed A stmt/s | Mixed B stmt/s |
|---:|---|---:|---:|---:|---:|---:|
| 1 | [Read stock quantity](../tests/benchmark/tpcc/warehouse-sql.md#sql-1) | 1000/1000 | 5,600,766 | 5,447,632 | 1,196,879 | 1,168,600 |
| 2 | [Read item price](../tests/benchmark/tpcc/warehouse-sql.md#sql-2) | 1000/1000 | 3,524,092 | 3,519,615 | 1,196,879 | 1,168,600 |
| 3 | [Insert order](../tests/benchmark/tpcc/warehouse-sql.md#sql-3) | 200/200 | 4,368,815 | 4,284,398 | 239,376 | 233,720 |
| 4 | [Insert five order lines](../tests/benchmark/tpcc/warehouse-sql.md#sql-4) | 200/200 | 2,782,067 | 2,739,688 | 239,376 | 233,720 |
| 5 | [Update stock](../tests/benchmark/tpcc/warehouse-sql.md#sql-5) | 1000/1000 | 3,455,043 | 3,529,453 | 1,196,879 | 1,168,600 |
| 6 | [Advance district order ID](../tests/benchmark/tpcc/warehouse-sql.md#sql-6) | 200/200 | 3,265,359 | 3,413,377 | 239,376 | 233,720 |
| 7 | [Apply customer payment](../tests/benchmark/tpcc/warehouse-sql.md#sql-7) | 100/100 | 1,022,704 | 1,021,972 | 119,688 | 116,860 |
| 8 | [Update warehouse YTD](../tests/benchmark/tpcc/warehouse-sql.md#sql-8) | 100/100 | 2,461,296 | 2,606,542 | 119,688 | 116,860 |
| 9 | [Update district YTD](../tests/benchmark/tpcc/warehouse-sql.md#sql-9) | 100/100 | 2,292,264 | 2,412,545 | 119,688 | 116,860 |
| 10 | [Append payment history](../tests/benchmark/tpcc/warehouse-sql.md#sql-10) | 100/100 | 3,122,756 | 3,240,441 | 119,688 | 116,860 |
| 11 | [Read customer](../tests/benchmark/tpcc/warehouse-sql.md#sql-11) | 100/100 | 984,572 | 980,508 | 119,688 | 116,860 |
| 12 | [Find latest order](../tests/benchmark/tpcc/warehouse-sql.md#sql-12) | 100/100 | 1,252,740 | 1,277,596 | 119,688 | 116,860 |
| 13 | [Read order lines](../tests/benchmark/tpcc/warehouse-sql.md#sql-13) | 51/52 | 301,063 | 302,635 | 61,041 | 60,767 |
| 14 | [Find oldest pending order](../tests/benchmark/tpcc/warehouse-sql.md#sql-14) | 100/100 | 1,204,805 | 1,231,421 | 119,688 | 116,860 |
| 15 | [Assign carrier](../tests/benchmark/tpcc/warehouse-sql.md#sql-15) | 100/100 | 1,105,388 | 1,124,075 | 119,688 | 116,860 |
| 16 | [Set line delivery dates](../tests/benchmark/tpcc/warehouse-sql.md#sql-16) | 100/100 | 627,317 | 628,022 | 119,688 | 116,860 |
| 17 | [Update customer deliveries](../tests/benchmark/tpcc/warehouse-sql.md#sql-17) | 100/100 | 1,176,401 | 1,214,019 | 119,688 | 116,860 |
| 18 | [Read district](../tests/benchmark/tpcc/warehouse-sql.md#sql-18) | 100/100 | 2,652,942 | 2,714,367 | 119,688 | 116,860 |
| 19 | [Count low stock](../tests/benchmark/tpcc/warehouse-sql.md#sql-19) | 100/100 | 1,997,324 | 2,115,417 | 119,688 | 116,860 |

## TPC-H-style analytical throughput

The existing analytical harness loads eight synthetic tables,
including 13,027 LINEITEM rows, and runs five adapted queries.
All five returned ORA-02070 when passed to the strict
`Batch::prepare_executable` API. The timings below use a parsed
statement and warmed native code. Runtime binding, data-dependent
joins and subqueries, aggregation and reply formatting stay in
the measured interval. A second timer includes SQL text parsing.
Both paths checked every result against the original SQL entry
point. Each cell uses 105 runs over five fresh processes, with
query and mode order rotated. Query/s is the reciprocal of median
single-query latency with one execution at a time.

| Query | Work | Pre-parsed ms | Pre-parsed query/s | SQL text ms | SQL text query/s |
|---|---|---:|---:|---:|---:|
| Q1 | Pricing summary | 2.997 | 333.7 | 3.008 | 332.4 |
| Q5 | Local supplier volumes | 3.197 | 312.8 | 3.258 | 307.0 |
| Q6 | Revenue | 0.405 | 2,471.4 | 0.413 | 2,419.6 |
| Q12 | Shipping modes | 0.956 | 1,045.5 | 1.012 | 988.0 |
| Q22 | Volumes by region | 1.318 | 759.0 | 1.319 | 758.1 |

The original harness, built from the same revision and rerun on
CPU 44, reported **8.059 ms** as its sum of five medians
using its standard one-warm-up, three-sample procedure.

### Analytical placement control on CPU 2

| Query | Work | Pre-parsed ms | Pre-parsed query/s | SQL text ms | SQL text query/s |
|---|---|---:|---:|---:|---:|
| Q1 | Pricing summary | 2.999 | 333.5 | 3.025 | 330.6 |
| Q5 | Local supplier volumes | 3.208 | 311.7 | 3.285 | 304.5 |
| Q6 | Revenue | 0.409 | 2,445.1 | 0.419 | 2,388.2 |
| Q12 | Shipping modes | 0.982 | 1,018.5 | 1.033 | 967.7 |
| Q22 | Volumes by region | 1.308 | 764.6 | 1.338 | 747.5 |

## Published vendor benchmarks

The publications use different workloads, data sizes, hardware,
connection counts and durability conditions. The same-data comparison
for the warehouse replay is the Clang control above. The published
results provide workload and scale context.

| Product | Published rate | Workload and test scope |
|---|---|---|
| Oracle TimesTen XE 22.1.1.2.0 | 7.8 million transactions/s at 64 connections, or 45 million lookups/s at 192 connections for reads only | Prepared C/ODBC TPTBM on a dual-AMD-EPYC host. One telecom table and 80% reads in the mixed test. [Oracle TimesTen benchmark](https://blogs.oracle.com/timesten/how-fast-is-timesten-xe) |
| Volt Active Data | Over 3 million transactions/s | Telecom charging workload on 27 database nodes with a separate client fleet. [Volt benchmark](https://www.voltactivedata.com/blog/2018/11/benchmarking-voltdb-on-the-cloud/) |
| SingleStore Universal Storage | 123,346 tpmC at 10,000 warehouses | Vendor TPC-C-derived workload with 256 leaf vCPUs. Its separate 10 TB TPC-H-derived test reported 22.83 seconds median cold latency. [SingleStore benchmarks](https://www.singlestore.com/blog/tpc-benchmarking-results/) |
| Exasol 2025.2.1 | 5,489,326 QphH at 1,000 GB | TPC-accepted composite result on one 160-core AMD EPYC server. [TPC result](https://tpc.org/tpch/results/tpch_result_detail5.asp?id=126062301&lang=&version=3) |

No matching per-query TPC-C or TPC-H figures for TimesTen were found
in the publications reviewed. The TimesTen numbers above are
for prepared telecom operations.

### Published per-query TPC-H rates at SF100

Exasol published the following query medians for Exasol 2026.1.0 and
ClickHouse 26.4.4.38 running sequentially on the same 32-vCPU AWS
machine with approximately 100 GB of TPC-H data. Query/s below is
`1000 / median_ms`. These figures belong to the vendor fixture.
Oracle Rust executed adapted SQL against a much smaller dataset.
[Published SF100 per-query measurements](https://www.exasol.com/blog/optimizer-gap-clickhouse/).

| Query | Exasol ms | Exasol query/s | ClickHouse ms | ClickHouse query/s |
|---|---:|---:|---:|---:|
| Q1 | 809.4 | 1.235 | 2,522.3 | 0.396 |
| Q5 | 221.9 | 4.507 | 1,771.9 | 0.564 |
| Q6 | 43.0 | 23.256 | 145.4 | 6.878 |
| Q12 | 86.2 | 11.601 | 802.1 | 1.247 |
| Q22 | 92.2 | 10.846 | 682.4 | 1.465 |

## All prepared warehouse placements

CPU is the first CPU in the contiguous worker mask. Rates are
requests/s. Paired delta and wins compare the current SQL sample
against the previous benchmark build in the same rotation.

| Trace | Workers | CPU | Prior SQL | Current SQL | Paired delta | Wins | Prepare ms | Execute ms | Scan C | Indexed C | C/SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 293,469 | 294,747 | +0.71% | 10/15 | 22.561 | 2.036 | 228,195 | 1,363,677 | 4.63× |
| A | 1 | 44 | 294,850 | 296,813 | +0.59% | 11/15 | 22.505 | 2.021 | 228,489 | 1,370,107 | 4.62× |
| A | 2 | 2 | 400,142 | 400,198 | +0.25% | 8/15 | 16.421 | 1.499 | 315,132 | 1,078,278 | 2.69× |
| A | 2 | 44 | 397,811 | 398,703 | +0.18% | 9/15 | 16.260 | 1.505 | 309,273 | 1,045,174 | 2.62× |
| A | 4 | 2 | 605,707 | 604,515 | +0.99% | 8/15 | 12.116 | 0.993 | 290,753 | 764,587 | 1.26× |
| A | 4 | 44 | 703,970 | 718,128 | +1.59% | 12/15 | 11.503 | 0.836 | 341,289 | 986,219 | 1.37× |
| B | 1 | 2 | 292,503 | 293,025 | +0.36% | 12/15 | 22.582 | 2.048 | 230,957 | 1,362,658 | 4.65× |
| B | 1 | 44 | 292,699 | 295,826 | +0.86% | 12/15 | 22.466 | 2.028 | 233,238 | 1,366,167 | 4.62× |
| B | 2 | 2 | 393,169 | 393,811 | +0.34% | 9/15 | 16.527 | 1.524 | 326,644 | 1,123,661 | 2.85× |
| B | 2 | 44 | 398,634 | 396,594 | -0.80% | 2/15 | 16.268 | 1.513 | 341,571 | 1,131,537 | 2.85× |
| B | 4 | 2 | 597,345 | 597,876 | +0.32% | 8/15 | 12.213 | 1.004 | 289,813 | 731,470 | 1.22× |
| B | 4 | 44 | 699,963 | 701,160 | +0.63% | 10/15 | 11.535 | 0.856 | 346,152 | 968,797 | 1.38× |

## Reproducibility

The measured binaries, SHA-256 manifest, input references, exact
analytical responses and raw samples are in the project work
directory `work/resident/prepared-refresh/`. The comparison engine
source matches the recorded Git revision. Start with
[the prepared C and SQL reference workflow](../oracle-rust-benchmarks.md#hand-coded-c-reference-for-the-resident-workload).
The isolated warehouse and analytical drivers use the original
trace and query fixtures. Their linked engine is the same release
library as the main replay. The analytical harness changes only
preparation, measurement, and output verification.
