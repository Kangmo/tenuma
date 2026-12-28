# Resident database throughput

## Native SQL and PL/SQL, 2026-12-27

The stock release binaries from 383fc65 and 5e58805 completed the same 600 mixed operations and five
analytical queries on one pinned thread. Alternating which version ran first
gave these five rounds. All nine final tables and all five query outputs also
matched the frozen baseline byte for byte in a separate verification pass.

| Round | Prior engine ops/s | Native ops/s | Prior engine ms | Native ms |
|---|---:|---:|---:|---:|
| 1 | 7545.08 | 11263.31 | 8.010 | 7.870 |
| 2 | 7536.20 | 11136.71 | 7.778 | 7.851 |
| 3 | 7660.74 | 11147.97 | 7.842 | 7.996 |
| 4 | 7076.24 | 11207.66 | 7.881 | 7.856 |
| 5 | 7536.68 | 11243.77 | 7.904 | 7.859 |
| **Median** | **7536.68** | **11207.66** | **7.881** | **7.859** |

The prior binary was built from 383fc65. Native execution with parameterized
numeric code increased mixed throughput 48.7%. The 0.022 ms analytical difference
is within the observed variation. These are adapted TPC-C and TPC-H workloads.
They run in volatile memory, with no replicated commit, and exercise SQL only.
No stored-procedure throughput is inferred from them.

### Same-host controls with the new compiler

A separate Rust comparison process uses the same seeded drivers and formats
results from both engines. This build uses standalone rustc and the optional
adapter described below. Its times differ from the stock release binaries.
Both SQLite configurations use the installed SQLite 3.46.1 library in memory.
Each round verified all 14 outputs with the same DDL and all nine final tables
with the extra indexes.

| Round | Native ops/s | SQLite ops/s | Indexed SQLite ops/s | Native ms | SQLite ms |
|---|---:|---:|---:|---:|---:|
| 1 | 10313.97 | 2643.49 | 15972.75 | 8.744 | 21.267 |
| 2 | 10432.54 | 2626.48 | 16005.92 | 8.740 | 21.168 |
| 3 | 10614.17 | 2676.73 | 16301.02 | 8.727 | 20.928 |
| 4 | 10442.84 | 2686.58 | 16125.75 | 8.722 | 21.320 |
| 5 | 10399.75 | 2686.39 | 16158.19 | 8.815 | 21.166 |
| **Median** | **10432.54** | **2676.73** | **16125.75** | **8.740** | **21.168** |

Oracle-rust completed 3.90 times the mixed operations of SQLite under the same
DDL. Adding the eight secondary indexes let SQLite complete 1.55 times the
oracle-rust rate. The result identifies an opportunity to improve index selection.
The indexed control was only run for the transactional workload.

## Earlier control and shared methodology, 2026-12-27

These are local, adapted SQL workloads. None qualify as audited TPC results.
The measured oracle-rust SQL engine is 383fc65, before mandatory native execution.
The rates include SQL parsing, execution and result formatting. They exclude loading,
index creation and verification. Neither database had to make a durable commit.

| Engine | Mixed operations/s, median of 5 | Five-query time, median of 5 |
|---|---:|---:|
| oracle-rust, volatile store | 7,087 | 8.562 ms |
| SQLite 3.46.1, :memory:, same DDL | 2,642 | 20.883 ms |
| SQLite 3.46.1, :memory:, eight additional indexes | 15,954 | unmeasured |

The tuned control completed 2.25 times as many mixed operations per second as
oracle-rust. The latter builds lazy lookups. Comparing only the declared primary
keys would hide the effect of index selection. Results include the cost of the
SQLite text adapter. They do not isolate storage-engine performance.

- One thread pinned to logical CPU 2 of an AMD Threadripper 3990X. Each process
  starts with an empty database. Engine order reverses on alternate rounds.
- Use the seeds, DDL, order, timing and generators in [tpcc.rs](src/bin/tpcc.rs)
  and [tpch.rs](src/bin/tpch.rs). The local probe uses the same Rust drivers,
  linked with the release library and the host SQLite C library. Its only SQL
  translations remove DATE from ISO string literals and use LIMIT 1 for FETCH
  FIRST 1 ROWS ONLY. It uses sqlite3_exec, one call per statement, with a
  callback formatting all result rows as delimited text. No prepared bindings.
- One warehouse. Each run completed 200 NewOrder operations plus 100 each of
  Payment, OrderStatus, Delivery and StockLevel. These are sequences of
  autocommit statements. All runs succeeded on 600 of 600 operations.
- The analytical data has 13,027 line items. Sum the warm medians of the five
  adapted queries Q1, Q5, Q6, Q12 and Q22 within each run.
- After timing, compare the nine final tables and the five query outputs in
  result order, ignoring headers and comparing numeric fields with relative
  tolerance 1e-11 or absolute tolerance 1e-9. All comparisons passed, including
  the nine tables from the additional-index runs.
- Additional SQLite indexes cover STOCK(s_i_id,s_w_id), STOCK(s_w_id,s_quantity),
  CUSTOMER(c_id,c_d_id,c_w_id), DISTRICT(d_id,d_w_id),
  ORDERS(o_c_id,o_d_id,o_w_id,o_id), ORDERS(o_d_id,o_w_id,o_carrier_id,o_id),
  ORDERS(o_id,o_d_id,o_w_id) and ORDER_LINE(ol_o_id,ol_d_id,ol_w_id).

| Run | Rust ops/s | SQLite ops/s | Indexed SQLite ops/s | Rust ms | SQLite ms |
|---|---:|---:|---:|---:|---:|
| 1 | 7083.73 | 2642.33 | 15954.17 | 8.823 | 21.200 |
| 2 | 7061.15 | 2625.38 | 15812.60 | 8.467 | 21.224 |
| 3 | 7086.54 | 2690.97 | 16257.09 | 8.556 | 20.821 |
| 4 | 7231.60 | 2630.02 | 15794.30 | 8.562 | 20.883 |
| 5 | 7212.07 | 2708.18 | 16150.88 | 8.718 | 20.865 |

## Published vendor results

| Source | Published measurement | What was measured |
|---|---:|---|
| [Oracle TimesTen XE](https://blogs.oracle.com/timesten/how-fast-is-timesten-xe) | 7.8 million transactions/s | TPTBM telecom mix, 80% reads, 64 connections, two AMD EPYC processors. Oracle also reports 45 million read-only lookups/s at 192 connections. |
| [Volt Active Data](https://www.voltactivedata.com/blog/2018/11/benchmarking-voltdb-on-the-cloud/) | Over 3 million transactions/s | Simulated 5G charging workload, 27 Google Cloud database servers and a separate client fleet. |
| [SingleStore](https://www.singlestore.com/blog/tpc-benchmarking-results/) | 123,346 tpmC | Vendor-derived TPC-C, 10,000 warehouses and 256 vCPUs, columnar Universal Storage. Its 10 TB analytical test reports 22.83 seconds for the median cold query. |
| [Exasol 2025.2.1](https://tpc.org/tpch/results/tpch_result_detail5.asp?id=126062301&lang=&version=3) | 5,489,326 QphH@1,000GB | Audited TPC-H composite score, one Dell PowerEdge R7715 with AMD EPYC 9845. |

A vendor ranking would require identical workloads, concurrency, data scale and
durability. [TPC-C counts qualifying New-Order completions](https://tpc.org/tpcc/faq5.asp)
in its specified transaction mix. Multiplying local mixed operations/s by 60 does
not produce tpmC. The five warm latencies also cannot yield TPC-H QphH.

## Reproducing the same-host controls

Use the repository's Rust toolchain and the system SQLite shared library on Linux
x86-64. The comparison runner uses taskset and timeout. Run this from the repository
root, replacing 2 with an available logical CPU. SQLite is linked only into the
two comparison drivers. The product has no SQLite dependency.

```sh
mkdir -p work/resident
export TMPDIR="$PWD/work/resident"
cargo build --release --locked --lib
rustc --edition=2021 --test tests/benchmark/compare.rs -o work/resident/check-comparison
work/resident/check-comparison
rustc --edition=2021 -O tests/benchmark/compare.rs -o work/resident/compare
work/resident/compare 2 target/release/liboracle_rust.rlib
```

The runner prints the evidence directory and the per-run rates. It builds private
copies of the drivers with a transport adapter, optional index creation, and
untimed result dumps. The generator, workload and timers are shared. It checks
the instrumentation locations and fails if a future driver change removes one.
Use the printed logs to inspect the SQLite runs. Any generated driver Markdown
uses the original template and does not identify the adapter.

## Hand-coded C reference for the resident workload

Use the [fully prepared execution comparison](#fully-prepared-execution-2026-12-27)
for current rates. Earlier tables record historical experiments with
different timing boundaries. The scripts below now reject those sample
formats. Text and parse-only replay are correctness controls.

On 2026-12-27 KST, 11 alternating rounds per configuration on the same host
used CPU 2, CPUs 2–3 or CPUs 2–5. Each process loaded the same nine tables
(18,211 rows), executed the same 600 operations and produced the same 2,551
SELECT results and 19,511 final rows at fixture precision. Each measurement
includes result collection and lazy engine index construction. File I/O,
fixture loading, final comparison and worker creation are outside the timer.
C includes worker synchronization. Separate preparation covers C dependency
scheduling and secondary index creation, or parsing all SQL ahead of time.

| Implementation at fb388e4 plus reference | Workers | Median preparation (ms) | Median execution (ms) | Operations/s |
|---|---:|---:|---:|---:|
| C scan | 1 | 0.003 | 2.674 | 224,387 |
| C scan | 2 | 0.003 | 1.961 | 305,994 |
| C scan | 4 | 0.003 | 2.358 | 254,487 |
| C indexed | 1 | 0.030 | 0.421 | 1,424,025 |
| C indexed | 2 | 0.029 | 0.473 | 1,269,036 |
| C indexed | 4 | 0.029 | 0.681 | 881,484 |
| SQL text | 1 | — | 56.360 | 10,646 |
| Pre-parsed SQL | 1 | 18.845 | 42.236 | 14,206 |

The C program reads only initial.tsv and requests. It uses fixed-scale integer
arithmetic, typed results, known dense keys, contiguous lines and five phases.
The indexed variant maintains a latest-order pointer per customer and a
pending-order queue per district. It waits for prior writers of the same
stock or district and serializes warehouse increments. One worker was fastest
with indexes. This short batch gave little opportunity to amortize barriers.
SQL text replay receives the exact statements emitted by the original driver.
It includes SQL parsing, planning, JIT, general SQL checks and text results.
Pre-parsing removes only lexing and parsing from the timed interval.
Both workloads are volatile and exclude transaction logging and replication.
The C rate is a specialization target, not a DBMS product score or tpmC.

From the repository root with Clang, llvm-profdata, full LLVM LTO support, pthreads, Rust and the sanitizers available,
run the following. Set trace to the fresh directory printed by check.sh.
Choose allowed CPU lists via CPU, PAIR and QUAD when necessary.

```sh
mkdir -p work/resident
export TMPDIR="$PWD/work/resident"
cargo build --release --locked --lib
bash tests/benchmark/tpcc/check.sh
bash tests/benchmark/tpcc/reference.sh "$trace"
bash tests/benchmark/tpcc/measure.sh "$trace" > "$trace/rounds.log"
bash tests/benchmark/tpcc/median.sh "$trace/rounds.log"
```

Use the same frozen directory and set REPLAY to a newly linked replay
executable in that directory when comparing another engine revision.
The checker rejects incomplete traces, wrong updates, invalid district keys
and invalid worker counts. A one-cent payment perturbation changes final state.

### Resident native loop

In 11 alternating old/new pairs on CPU 2 against exactly the same frozen
workload, median SQL text throughput rose from 10,966 to 14,721 operations/s
(+34.2%). Pre-parsed SQL rose from 14,549 to 22,404 (+54.0%). The original
unmodified TPC-C driver in seven pairs rose from 11,459 to 15,504 (+35.3%).
The sum of five analytical query medians changed from 7.699 to 7.856 ms
(+2.0% elapsed). The change targets short filtered queries. All five
analytical outputs and nine final tables matched the original byte for byte.
The 2,000 NewOrder reads fell from 345,045 to 123,038 allocations and from
33,676,851 to 7,772,560 allocated bytes in the instrumented driver.

### Fully optimized LLVM reference

The earlier reference used GCC 15.2 at -O3. The current runner requires
Clang. On this host Clang 21.1.8 and llvm-profdata 21.1.8 used
`-O3 -DNDEBUG -march=native -mtune=native -flto=full` with LLVM profile
feedback. Both verified four-worker modes trained on the same dataset.
This favors specialization to this workload. The verbose link recorded
the LLVM 21 plugin, znver2, O3 and the merged profile. compiler.log preserves
the commands. Address and undefined-behavior instrumentation ran separately.

| 11 paired rounds | 1 worker | 2 workers | 4 workers |
|---|---:|---:|---:|
| Clang C scan, operations/s | 255,081 | 360,736 | 284,772 |
| Clang C indexed, operations/s | 1,456,594 | 1,325,946 | 918,764 |
| SQL text at 734978e, operations/s | 14,750 | — | — |
| Pre-parsed SQL at 734978e, operations/s | 21,879 | — | — |

The one-worker indexed loop took 0.412 ms after 0.028 ms of preparation.
Pre-parsed SQL took 27.424 ms after 19.467 ms of parsing. Every repetition
passed the same output checks. SQL and C both ran with CPU affinity.

### Atomic parallel SQL batches

The Rust library exposes `sql::batch::Batch::prepare(&mut store, &statements, workers)`
and `execute()`. This is an opt-in plan for a closed sequence of independent
single-table statements. It operates on one resident store and commits no
outer transaction. It rejects unproven dependencies before launching. Each
worker runs native SQL in order for its tables. Private table versions are
published together after success. No database is replicated per worker.

The first 11 paired runs gave 13,325 / 21,076 / 25,071 operations/s for
1 / 2 / 4 SQL workers. Indexed Clang achieved 1,341,937 / 1,204,401 / 936,907
in those rounds. Timing includes scoped SQL thread startup, result strings
and atomic publication. The C worker timer excludes thread creation. SQL
receives a recorded statement sequence. The direct C implementation derives
its own order IDs and line amounts during execution. This measures execution
of known SQL, without application round trips or dynamic SQL construction.

After binding the 2,300 direct reads and 1,800 updates before launch, the
same 11-round experiment gave 23,486 / 25,645 / 27,219 SQL operations/s.
The four-worker median execution time fell to 22.043 ms. Median preparation
rose to 33.205 ms, so this optimization alone did not improve total latency
for a one-off four-worker batch. Clang indexed C in these rounds reached
1,411,492 / 1,258,994 / 917,361 operations/s.

### Scoped row undo

The current batch borrows each touched table exclusively and saves displaced
rows until all workers succeed. This avoids copying untouched rows when no
other reader needs the previous version. Existing snapshots still use
copy-on-write. Eleven paired rounds gave the following medians.

| Workers | SQL prepare ms | SQL execution ms | SQL operations/s | Clang scan operations/s | Clang indexed operations/s |
|---:|---:|---:|---:|---:|---:|
| 1 | 33.148 | 22.172 | 27,061 | 258,606 | 1,491,840 |
| 2 | 33.092 | 17.685 | 33,928 | 307,119 | 1,293,449 |
| 4 | 33.259 | 15.032 | 39,914 | 291,018 | 951,241 |

The timed SQL batch scaled 1.48× from one to four workers. Indexed C
remained 23.8× faster at four workers. Sequential SQL text in the same
rounds reached 14,554 operations/s. Adding SQL preparation to execution
still costs more than running the SQL text once.

Including parsing, binding and execution in each sample, the M39e
one/two/four-worker medians were 10,935 / 11,925 / 12,529 operations/s.
These rates use the median of per-sample totals.

### Parallel parsing and compilation

After parallelizing both stages, 21 alternating four-worker pairs against
the preceding build improved the median including preparation from 11,618
to 16,273 operations/s (+40.1%). The following separate 11-round comparison
runs all modes with the same CPU masks and the verified Clang reference.

| Workers | SQL prepare ms | SQL execution ms | SQL ops/s | SQL with preparation | Clang indexed ops/s | Clang with preparation |
|---:|---:|---:|---:|---:|---:|---:|
| 1 | 34.204 | 24.970 | 24,029 | 10,144 | 1,238,250 | 1,114,999 |
| 2 | 30.012 | 17.019 | 35,254 | 12,786 | 1,059,584 | 1,000,627 |
| 4 | 21.330 | 16.209 | 37,016 | 16,315 | 871,734 | 809,854 |

The sequential SQL text control was 10,328 operations/s. The four-worker
SQL batch reached 1.58× this rate including preparation. The corresponding
indexed C reference was 23.5× faster during execution and 49.6× faster
including the measured setup. Both modes exclude fixture loading. The C
program starts with typed requests, creates threads outside the timer and
has no rollback service. SQL starts with text, includes scoped thread
creation and can roll back the full batch. Neither rate measures durable
commit throughput. Higher worker counts did not benefit indexed C on this
small fixture. Host scheduling affects the sub-millisecond measurements.

## Durable batch correctness control

Build the client and library with `cargo build --release --locked --bin oracle --lib`.
Run `bash tests/benchmark/tpcc/check.sh` and set `trace` to the printed trace directory.
From the repository root run the checks in order.

```sh
for n in 1 2 4; do
    WORKERS=$n bash tests/benchmark/tpcc/durable.sh "$trace" || break
done
```

The control validates the sequential replay against the fixture, then
exports its exact SQL replies and table queries. A new service loads the
fixture in one transaction. It publishes the 4,851 statements as a second
transaction, advancing generation 2 to 3. The harness compares every
response byte, kills its own primary with SIGKILL, starts the other member
and compares all nine tables including 19,511 rows. All three worker counts
passed. This checks one durable commit for the whole workload. It does
not measure independent transaction throughput or tpmC.

## Packed numeric counts, 2026-12-27

The stock-level loop in the C reference reads quantities directly. The SQL
compiler can now use a numeric equality index to select a group, pack a
second numeric column and issue an SSE2 count for a range comparison.
The threshold is an argument to generated code. Append and update discard
the packed values. One index retains at most one projection of up to 1 MiB.
Mixed values, very large groups and small candidate lists use the existing
native row loop. A traced execution used the SIMD path for all 100 stock
counts.

Eleven alternating verified rounds on the same 600-operation trace yielded
these median mixed operations per second. The timing boundaries and CPU sets
are those of the parallel comparison above.

| Workers | SQL execution | SQL including preparation | Clang scan execution | Clang indexed execution | Clang indexed including setup |
|---:|---:|---:|---:|---:|---:|
| 1 | 31,813 | 11,812 | 258,499 | 1,460,711 | 1,379,193 |
| 2 | 39,416 | 14,718 | 375,585 | 1,281,334 | 1,217,036 |
| 4 | 48,331 | 19,216 | 274,373 | 911,761 | 877,273 |

The sequential SQL text control reached 15,761 operations/s. Four workers
gave 1.52× the single-worker batch execution rate. Indexed C on four workers
remained 18.9× faster in execution and 45.7× faster including measured setup.
Its single-worker result was faster still. C starts with typed inputs and
excludes thread creation. SQL starts with text, creates scoped workers,
formats responses and supports rollback. These volatile rates do not
measure durable transactions or official TPC metrics.

Separate alternating pairs against e1e7877 isolate the engine change more
closely than comparing runs from different times. Across 21 pairs on four
workers, median execution went from 48,769 to 49,560 operations/s. Including
preparation it went from 19,838 to 20,022. These small whole-workload
differences may include scheduling noise. An allocation-instrumented
control reproduced all nine final tables and all five analytical outputs.

A separate single-core CLI check took the stock table and its 1,000
updates from that trace. After setup it submitted all 100 count queries
including SQL parsing, output and process exit. Across 21 alternating
pairs on CPU 2 the median fell from 8.04 ms to 2.24 ms (3.59×). Every
reply matched. This isolated operator benefit did not translate into a
similar gain for the full parallel workload.

## Ordered resident projection, 2026-12-27

All 251 ordered reads in the replay used a compiled resident projection
with resolved sort columns. Numeric top-one queries use linear selection,
keeping the first matching row in a tie. Mixed values use the SQL
comparator and stable sort. The implementation still projects candidates
before selecting the first row. The C reference maintains specialized
order indexes.

| Workers | SQL execution | SQL including preparation | Clang scan execution | Clang indexed execution | Clang indexed including setup |
|---:|---:|---:|---:|---:|---:|
| 1 | 39,587 | 12,216 | 256,738 | 1,464,350 | 1,366,164 |
| 2 | 52,261 | 15,873 | 368,475 | 1,262,347 | 1,195,679 |
| 4 | 58,157 | 20,212 | 279,444 | 892,605 | 859,118 |

These are median mixed operations/s over 11 verified alternating runs with
the same timing and workload limits as above. The four-worker SQL batch
reached 1.47× its one-worker execution rate. Including preparation, it
reached 1.18× the sequential text control of 17,116 operations/s. Indexed C
was 15.3× faster during four-worker execution and 42.5× faster with setup.
The SQL preparation median was 19.31 ms compared with 10.32 ms for execution.
Each total rate comes from the sum of timings within the same trial.

In 21 separate alternating pairs against ad9150b, four-worker execution
rose from 48,866 to 58,499 operations/s (+19.7%). The corresponding rates
with preparation were 19,351 and 20,737 (+7.2%). On the allocation probe
the 351 order-status and delivery SELECTs used 51,059 allocations, down
from 90,900. Their allocated bytes fell from 8,790,910 to 4,144,870.
All five analytical outputs and all nine final tables matched the frozen
baseline.

## Parameterized native batches, 2026-12-27

The C reference loads typed request values into an existing program. SQL
now shares bound code within each table in a batch. Matching expressions
keep their own arguments, scratch space and results. The original workload
reused 8,131 scalar bindings. A separate allocation probe measured 34,158
binding allocations (8,197,738 bytes), down from 132,566 (19,092,284 bytes).

Both seeds use the original driver. To reproduce the second dataset, run
`TPCC_SEED=5450434320261228 bash tests/benchmark/tpcc/check.sh`. This sets
a hexadecimal u64 in the private driver only. The original seed ends in
1227. The new one has 2,552 reads and 4,852 statements, one extra read
because OrderStatus found one more order. Both have 2,300 writes. Copy
the original trace's optimized `reference` executable to the second trace
directory and use the same `measure.sh` and `median.sh` commands. Keeping
the original PGO training data fixed tests the second seed independently.

Median mixed operations/s from eleven alternating rounds on each trace,
with input loading excluded. Each process verifies the row and read
oracles. A separate run checks all response bytes, including DML counts.

| Seed suffix | Workers | SQL execution | SQL incl. preparation | Clang indexed execution | Clang indexed incl. setup |
|---|---:|---:|---:|---:|---:|
| 1227 | 1 | 44,682 | 14,330 | 1,438,797 | 1,348,136 |
| 1227 | 2 | 47,995 | 17,285 | 1,229,657 | 1,169,431 |
| 1227 | 4 | 63,058 | 24,021 | 917,036 | 871,017 |
| 1228 | 1 | 47,433 | 15,177 | 1,397,465 | 1,307,831 |
| 1228 | 2 | 55,020 | 18,961 | 1,243,472 | 1,172,182 |
| 1228 | 4 | 63,773 | 25,070 | 872,108 | 837,954 |

In separate 21-pair runs against 5b71128 on four workers, median binding
time fell from 12.94 to 6.91 ms on the first seed and 10.97 to 6.00 ms
on the second. Median end-to-end throughput rose from 17,400 to 21,572
and from 19,838 to 23,660 operations/s, gains of 24.0% and 19.3%.
These pairs isolate the change under the same host conditions. Their
absolute rates differed from the 11-round comparison.

On the original trace, four-worker indexed Clang C was still 14.5× faster
during execution and 36.3× faster including measured setup. C uses typed
requests and specialized indexes, creates threads outside the timer and
does not implement transaction rollback. SQL includes thread launches,
reply formatting and atomic batch rollback. These measurements exclude
replicated commit and are not official tpmC.

## Literal validation and scanning

The lexer now parses numeric tokens from slices of the original SQL
and validates exponent syntax and range. The supported one- and two-byte
operators are recognized without searching a list. Eleven alternating
four-worker pairs against b1e0f0c on CPUs 2–5 gave 26,028 to 27,521
operations/s including preparation on the first seed and 23,348 to 25,841
on the second. Both datasets produced identical replies and recovered
tables. Use the within-run pairs to assess this change. The host load
differs between measurement windows.

## M39k — where the resident workload spends time

Run `bash tests/benchmark/tpcc/costs.sh "$trace"` after check.sh and a
release library build on Linux. The script emits the directory containing
raw strace, meter, timing and validation logs. CPU and QUAD select affinity.
The plain and instrumented builds use the same SQL library. Five plain
samples per case, one counter run and a separate syscall trace. Loading,
snapshot comparison and read verification are outside the phases.
getrusage includes the two marker writes. Allocation bytes include the
full requested capacity of each realloc and do not estimate peak memory.

Four workers, CPUs 2–5, 4,851 statements, primary seed. Median wall and
aggregate process CPU in milliseconds. Calls are syscall entries under
tracing and include worker startup and teardown. Contention varies by run.

| Phase | Wall | CPU | Kernel CPU | Alloc | Realloc | Requested bytes | Calls | RW to RX |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Parse | 7.44 | 20.45 | 8.65 | 195283 | 15655 | 22524492 | 1771 | 0 |
| Bind | 5.38 | 11.39 | 4.90 | 33105 | 1053 | 8197738 | 587 | 124 |
| Execute | 9.24 | 19.47 | 7.77 | 53710 | 12767 | 5355733 | 961 | 207 |

In execution there were 210 mmap, 307 munmap, 207 executable protection
changes, 73 other mprotect and 116 futex entries. The second seed also
had 207 publications. No file IO was observed in these execution windows.
Stack traces from separate strace -k runs located parse-time writable
mprotect in glibc arena allocation. Most traced execution futex stacks
involved libc malloc and free. The workers are recreated at phase boundaries.
Of the single-worker executable changes, 200 came from typed UPDATE
assignment compilation, five from resident projection shapes and one
each from mutation and packed count. Binding published 100 ordered filters,
20 numeric programs and one batch program. These are per-site or per-shape
costs. The isolated warmed loops recorded zero syscalls across all 24 cases
on both seeds. This observation excludes durable log writes and replication.

Single-worker execution used 54,087 allocations and 12,770 reallocations.
A separate diagnostic build captured native stacks to the first JIT boundary
at every request. The count and requested bytes matched the regular meter.
Nearest symbol groups include formatting and Value::to_text (21,413),
opening result rows (10,879), the mutation update callback (10,300),
index extension (5,470), Update::execute (5,444), and cloning candidate
lists (3,751). These counts are mutually exclusive. They do not assign
elapsed time to functions. The hand-coded C driver preallocates tables and
uses typed results. Its timed loop avoids the full SQL reply contract.

| Warm operation on 1,024 rows | µs per statement | Alloc | Realloc |
|---|---:|---:|---:|
| Numeric count | 21.84 | 14 | 3 |
| Numeric projection | 61.20 | 1037 | 11 |
| Text projection | 93.95 | 2061 | 11 |
| Numeric formatting alone | 242.94 | 3074 | 1034 |
| Update with no hits | 20.72 | 21 | 7 |
| Update all, no key | 226.54 | 2081 | 8 |
| Update one by key | 6.90 | 29 | 7 |
| Update all, unchanged primary key | 21248.67 | 4129 | 8 |

Count and zero-hit mutation allocations stayed flat from 64 to 1,024 rows.
Direct projection allocates a row vector and clones each text value.
Formatting produces per-cell strings, a vector, and a joined row. Updating
stages an owned row and copies its string before applying the change.
The unchanged-key case took 98, 1,366 and 21,249 µs at 64, 256 and 1,024
rows. validate_candidate rebuilds key lists and compares each candidate
to the other rows, looking up staged changes for each comparison. The
benchmark's large writable tables lack those keys, so this scaling issue
cannot explain its entire gap to C. CPU hardware events were unavailable
under the host perf policy. No cycle or cache-miss estimates are inferred.

Code inspection adds another cost that strace cannot observe. For each
non-packed direct scan candidate, the generated loop calls a native
iterator helper and a predicate helper. The latter fills the numeric frame
from typed slots and calls the compiled expression. For a match the loop
calls either a counter helper or one row-opening helper plus one helper
per projected column. Each generated call checks for errors. This is a
call count from src/mlir/direct.rs, src/jit_emitter.rs and src/codegen.rs.
The experiment does not isolate the cost in cycles of any one call.

## M39l — direct result formatting

One response buffer replaces per-cell and per-row formatting buffers.
The 1,024-row whole-number projection took 29.30 µs to format, previously
242.94 µs. The operation made one allocation and no reallocations at
64, 256 and 1,024 rows. Arbitrary strings and wider replies may still grow.
Four-worker execution of seed A made 41,617 allocation and 8,149 growth
requests, down 25.1% combined. Bytes requested fell from 5,355,733 to
5,038,430. There was no change to parsing or binding.

Fifteen alternating trials per seed and worker count. Median mixed
operations/s for execution, with the rate including preparation in
parentheses. Each run validated the complete read stream and all tables.
Seed A is the default and seed B uses TPCC_SEED=5450434320261228.
The indexed Clang reference used the same profile-trained binary on both.
Its workers start before the timed loop. SQL includes worker startup,
formatting and rollback bookkeeping. Neither timing includes durable commit.

| Seed | Workers | Prior SQL | Direct formatting | Indexed C |
|---|---:|---:|---:|---:|
| A | 1 | 46,858 (16,383) | 50,541 (16,815) | 1,364,176 (1,261,153) |
| B | 1 | 46,959 (16,414) | 50,958 (16,905) | 1,377,958 (1,295,782) |
| A | 4 | 65,240 (25,744) | 63,152 (25,080) | 854,251 (824,562) |
| B | 4 | 65,743 (26,508) | 67,751 (27,050) | 896,706 (856,793) |

One-worker execution won 29 of 30 pairs. Four workers won 19 of 30,
with opposing shifts in the two seed medians. The four-worker timings
do not establish a repeatable throughput improvement. The C gap remains
large. A separate service run on each seed checked every reply byte
against the earlier binary, killed the writer and compared all restored
tables with the earlier output.

## M39m — unchanged numeric primary keys

An UPDATE now binds key lists once and checks whether a current resident
index proves an unassigned single-column key distinct. Nullable data with
actual NULLs, nonnumeric values, rounded collisions, assigned keys and
composite keys retain the comparison path. A cold update can build an index
even when residual predicates eventually reject all candidates.

Five untraced samples per warmed case on CPU 2. Median µs per SQL statement,
including staging, validation and publication in the volatile store.

| Rows | Change all payloads before | After | Change one by key before | After |
|---:|---:|---:|---:|---:|
| 64 | 99.67 | 15.17 | 2.18 | 1.94 |
| 256 | 1,378.63 | 56.11 | 3.11 | 1.90 |
| 1,024 | 21,451.29 | 219.35 | 6.91 | 1.89 |

At 1,024 rows the primary-key case made 2,083 allocations (previously
4,129), two more than the table without a key. A separate test committed
all 1,024 updates, rolled back a second transaction after a duplicate,
killed the writer with another update pending and checked every recovered
row plus the committed generation.

The earlier Clang comparison was repeated with the same trace files and
15 alternating rounds. Four-worker execution rates on seeds A and B were
67,724 and 68,099 mixed operations/s, previously 67,339 and 68,495.
Including preparation they were 26,726 and 27,205. The corresponding
indexed C execution rates were 955,235 and 910,238. The key optimization
has little effect on this schema because the larger mutable tables have
no declared primary key. No generalized speedup is inferred.

## M39n — parameterized typed assignments and ordered filters

The reference delivery loop supplies request values to one compiled routine.
The SQL compiler now reuses typed-only scalar kernels and ordered predicate
code within each table. Each invocation has separate input values. Ordinary
and oversized predicates still use the same native emitter. The two seeded
runs alternate the previous release, new SQL replay and the same Clang
indexed binary for 15 rounds per worker count on CPUs 2 and 2–5. Medians
are mixed operations/s with the preparation-inclusive rate in parentheses.

| Seed | Workers | Prior SQL | Cached SQL | Indexed C |
|---|---:|---:|---:|---:|
| A | 1 | 50,711 (16,769) | 68,144 (19,013) | 1,416,735 (1,331,171) |
| B | 1 | 51,172 (17,087) | 68,311 (19,112) | 1,403,650 (1,318,279) |
| A | 4 | 67,681 (27,541) | 149,743 (34,063) | 912,199 (872,666) |
| B | 4 | 67,160 (26,630) | 135,943 (33,644) | 916,443 (877,806) |

The SQL change won all 60 execution pairs and all 60 preparation-inclusive
pairs. Four-worker throughput more than doubled during execution. The C
loop remains 6.1–6.7 times faster. It works with predecoded requests,
specialized indexes, typed outputs and no SQL transaction rollback.
These volatile rates exclude durable publication and do not measure tpmC.

On A the one-worker binder now publishes 22 executable mappings instead
of 121, and four workers publish 25 instead of 124. Execution publishes
nine at either width, previously 207. For one worker, execution syscall
entries fell from 716 to 23. With four workers, traced contention varies
widely. The latest trace included 447 futex calls in execution. In the
separate counter run, four-worker execution made 40,427 allocations and
7,357 growth requests. Plain five-run median times were 7.36 ms parsing,
5.15 ms binding and 3.93 ms executing. Preparing the batch now dominates.

## Independent durable transactions, 2026-12-27

Run `bash tests/benchmark/tpcc/commits.sh TRACE_DIRECTORY` after
`check.sh`. The trace records the byte boundaries of the original 600
requests. Each is sent in its own one-worker batch to a local HA primary
with a warm standby. These are end-to-end service measurements including
SQL preparation, socket I/O, serialization retries and synchronous storage.
They are separate from the volatile prepared execution comparison.

Each row below is one verified run on CPUs 2–5 and local ext4 storage.
Latency starts at the first send and includes explicit conflict retries.
Throughput includes all five phases and dependency waits. The two seeds
ran successively, so differences may include changes in storage load.

| Seed | Clients | Requests/s | Median ms | p99 ms | Serialization aborts |
|---|---:|---:|---:|---:|---:|
| A | 1 | 18.22 | 78.1 | 109.2 | 0 |
| A | 2 | 18.12 | 78.2 | 767.1 | 253 |
| A | 4 | 18.12 | 80.7 | 1254.9 | 692 |
| B | 1 | 12.74 | 109.5 | 139.2 | 0 |
| B | 2 | 12.59 | 112.3 | 780.2 | 251 |
| B | 4 | 12.75 | 112.9 | 1861.6 | 732 |

Each run checked all replies, 400 independent commits and 200 reads,
then killed the writer with an open write. All nine tables at generation
402 survived promotion and another kill followed by cold restart, byte
for byte. Initial comparison to serial execution permits independent
append order and less than 1e-7 absolute drift in W_YTD. Only an explicit
ORA-08177 is retried. An uncertain commit fails the experiment.

A separate traced NewOrder transaction spent 125.315 ms inside 14 serial
fsync calls. Eight protected four changed tables in two copies, two
protected the catalogs, two the copy directories, one the next manifest
and one the directory after rename. This single diagnostic sample
identifies a storage cost per commit. It does not measure per-row cost.

## Fully prepared execution, 2026-12-27

Use the [reproduction commands](#hand-coded-c-reference-for-the-resident-workload).
For each fresh process, fixture loading precedes both clocks.
SQL preparation parses the complete trace, binds every statement with
`Batch::prepare_executable`, prepares literal insert rows and compiles
all scan, mutation, packed-count and scalar variants. No transaction runs
during preparation. The plan is single-use. A request requiring generic
dispatch fails the run. The comparison times only `plan.execute()`.
It includes partition setup, worker launch, current-version index builds,
row validation, undo, text replies, result ordering, joins and cleanup.

C preparation schedules dependencies and builds its initial secondary
indexes. Both C modes measure worker launch through join. The additional
`loop_ns` field retains the old barrier interval. The optimized reference
uses integer cents, fixed schema and typed results. It omits SQL formatting
and rollback. The two engines use different schedules with the same
observed results. Both omit durable logging and replication. Compare
these rates only as local mixed operations per second. They are not tpmC.

Clang 21.1.8 used -O3, -march=native, -mtune=native, full LLVM LTO
and profile feedback from verified four-worker scan and index runs on
seed A. The identical binary ran both seeds. Each entry is a median of
15 rounds with alternating order on CPUs 2, 2–3 or 2–5. A is the default
driver seed and B is 5450434320261228. All 270 measured runs checked read
results and final state. Each SQL run also compared every response byte
with serial execution. All ten exported data and control files per seed
matched the preceding release. A separate HA run for each seed compared
every reply and all nine tables after a process kill and cold restart.

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Indexed C / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 24.769 | 7.944 | 75,529 | 239,088 | 1,117,789 | 14.80× |
| A | 2 | 19.029 | 5.371 | 111,720 | 321,015 | 957,677 | 8.57× |
| A | 4 | 13.440 | 3.566 | 168,273 | 266,742 | 707,754 | 4.21× |
| B | 1 | 23.871 | 7.361 | 81,510 | 249,042 | 1,224,130 | 15.02× |
| B | 2 | 17.598 | 5.090 | 117,870 | 351,315 | 1,015,766 | 8.62× |
| B | 4 | 13.618 | 3.941 | 152,228 | 282,450 | 700,158 | 4.60× |

Four-worker indexed C preparation took 0.028 ms on each seed. Its
barrier-to-barrier rates were 924,143 and 906,613 ops/s. Starting and
joining workers takes a sizeable fraction of this small C workload.
Prepared SQL scaled by 2.23× and 1.87× from one to four workers.

On both seeds the isolated one- and four-worker traces recorded **zero**
executable publications in execute, down from nine. Binding published
53 and 56 respectively, including fallback code. Single-worker execution
made 24 munmap calls and one brk. Four-worker execution made 140 and
131 syscall entries, including 21 and 10 futex calls. All 24 isolated
warm row-loop tests per seed had zero syscall entries. In a separate
allocator run with four workers, execution used 35,672 allocations and
7,294 growth requests on A, and 35,628 and 7,285 on B. These are
workload totals, including setup and teardown of the worker partitions.

A separate one-worker stack capture on A matched the counter totals
exactly, with 43,346 allocation or growth requests for 4,646,814 bytes.
The nearest engine symbols attributed 10,879 to creating result rows,
10,100 to the update callback, 5,470 to index extension, 5,444 to the
outer update function, 4,702 to formatting and 3,751 to copying index
hits. The first two groups account for 48.4% of all requests. This counts
allocator requests, not elapsed time. Traced timings are excluded above.

### Borrowing resident index hits

Repeated the same prepared comparison after removing candidate copies.
Each round runs the new executable, the frozen executable from 04d1e27
and the same two optimized C modes in alternating order. Old and new SQL
use the same strict entry point and frozen controls. The last column
is the median percentage change within 15 matched SQL pairs.

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 24.006 | 7.280 | 82,422 | 235,897 | 1,191,590 | +1.35% |
| A | 2 | 19.157 | 5.830 | 102,923 | 290,124 | 1,003,611 | −0.50% |
| A | 4 | 13.692 | 3.929 | 152,709 | 252,636 | 719,161 | +0.96% |
| B | 1 | 24.251 | 7.299 | 82,201 | 228,754 | 1,172,803 | +0.91% |
| B | 2 | 18.977 | 5.818 | 103,128 | 311,132 | 1,020,561 | −0.29% |
| B | 4 | 13.570 | 3.890 | 154,253 | 264,541 | 723,409 | +0.39% |

The four-worker C advantage was 4.71× and 4.69×. With two workers the
change slightly reduced paired throughput. At four workers the new
code won 11/15 and 8/15 pairs. Individual measurements varied enough
that the median rates in isolation can be misleading. For example,
the four-worker baseline median on B was 167,247 ops/s in this run.
The paired results do not establish a consistent speedup.

A separate A trace confirmed the one-worker count fell from 43,346
allocation or growth requests to 39,595. Four workers went from 42,966
to 39,215. Each saved exactly 3,751 allocations and 297,360 bytes of
requested capacity. No allocation stack ended in the probe function.
Creating result rows (10,879) and staging updates (10,100) now account
for 53.0% of one-worker requests. Neither execution trace contained an
executable publication. The isolated warm row loops recorded no syscalls.
C coordinates one pthread per worker from the main thread. SQL uses
the caller for one worker lane. Both
rates include their respective worker orchestration and joins.

### Projection after native selection

The C reference records only the requested rows. The generated SQL scan
now collects positions in worker-local scratch, applies ORDER BY and
FETCH, then emits the selected fields into the reply. Typed callers
retain owned rows. The same projected value accessor feeds comparison
and output. Initial scratch growth and SQL formatting are timed.

The following are 15-round medians against the same Clang binary, two
frozen data sets, CPU masks and launch-through-join clocks. The last column
compares each prepared SQL sample with its paired b138820 executable.
The new build won 85 of 90 pairs. Each SQL reply, all observed reads and
all final tables matched. Both single-batch durable recovery runs passed.

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 23.627 | 6.700 | 89,547 | 241,831 | 1,223,631 | +7.85% |
| A | 2 | 18.807 | 5.228 | 114,771 | 290,357 | 1,023,880 | +10.26% |
| A | 4 | 13.596 | 3.523 | 170,326 | 265,545 | 738,565 | +10.38% |
| B | 1 | 23.949 | 6.798 | 88,267 | 229,373 | 1,217,439 | +6.69% |
| B | 2 | 18.907 | 5.224 | 114,852 | 286,135 | 1,058,630 | +9.02% |
| B | 4 | 13.606 | 3.513 | 170,789 | 250,200 | 700,959 | +10.81% |

The four-worker indexed C gap remains 4.34× on A and 4.10× on B.
These single-use SQL plans include current-version index building and
write validation. The reference has dense keys and specialized indexes.

For 16 prepared projections of an ID and a fixed-width string, allocation
counts were 28 at 64, 256 and 1,024 matching rows, down from 2,091,
8,235 and 32,811. This also held for ORDER BY ID DESC FETCH FIRST 1.
Growth requests were 5, 7 and 9. The selection buffer stores one position
per hit, so its capacity still scales with cardinality. The full 1,024-row
reply test requested 805,153 bytes, compared with 19,489 for top-one.
The small probes included two munmap calls on plan destruction and up to
three brk entries on the larger results.

The full A trace used 26,106 allocation or growth requests on one worker
and 25,730 on four, down from 39,595 and 39,215 respectively. No late
executable publication occurred. The independent one-worker native stack
capture found 2,551 result buffers for 2,551 reads and six selection
buffer allocations or growths. The largest remaining groups were the
UPDATE callback (10,100), index extension (5,470) and outer UPDATE
function (5,444). Those counts identify allocation sites, not CPU time.

## Bounded file synchronization, 2026-12-27

These are independent HA requests through the Unix socket, including
SQL preparation, replies, retries and storage. Use the [durable workload
procedure](#independent-durable-transactions-2026-12-27). The prepared SQL
versus C measurements above exclude preparation on both sides.

A private NewOrder file set contained 1,350,408 bytes across ten files.
Serial writes and syncs took a median 63.29 ms over seven trials. Staging
first and syncing serially took 63.09 ms. Four simultaneous syncs took
38.05 ms and eight took 25.98 ms. In a second sweep both ten and twelve
lanes took 13.95 ms. The implementation caps each group at ten files.

For one traced NewOrder, the time from the start of the first file sync
to completion of the last fell from 67.109 to 12.763 ms. The window
through the root directory sync fell from 92.645 to 38.829 ms. The trace
verified the same 14 successful fsync calls in both versions. All ten
inactive file syncs finished before either replica directory sync. Both
directories finished before CURRENT.next, rename and the root sync.
Denying helper startup restored serial syncs with all barriers intact.

Each row below is one complete 600-request run on CPUs 2–5 with a standby.
The two seeds ran successively on shared storage. Each run verified all
400 acknowledged commits and 200 reads, then recovered generation 402
and all nine tables after writer loss and a second cold restart.

| Seed | Clients | Requests/s | Median ms | p99 ms | Serialization aborts |
|---|---:|---:|---:|---:|---:|
| A | 1 | 43.88 | 30.3 | 49.0 | 0 |
| A | 2 | 44.70 | 31.4 | 237.0 | 298 |
| A | 4 | 43.66 | 33.9 | 340.0 | 765 |
| B | 1 | 42.11 | 30.4 | 56.1 | 0 |
| B | 2 | 31.29 | 44.2 | 287.7 | 295 |
| B | 4 | 31.54 | 47.4 | 639.9 | 894 |

More concurrent clients still contend for the single published generation.
A stale snapshot requires a retry even for disjoint writes. Storage load
varied between runs, so use the paired comparison below to estimate the
change attributable to file synchronization.

For 40 paired NewOrders, median client latency fell from **114.44 ms to
42.74 ms**. The median within-pair reduction was **62.59%**. The new
writer won 40 out of 40 pairs. Two fresh private primaries on CPUs 2–5
loaded the same seed A fixture without a standby. One client per binary
sent the first 40 NewOrders as individual auto-committed batches,
alternating which binary ran first on each pair. Each timer covered the
request and full reply. Every reply matched the fixture, both writers
reached generation 42 and all nine final table queries matched. This
isolates a client-visible storage improvement on this filesystem. It
does not establish power-loss safety or a hardware NUMA scaling result.

## Staging assigned cells, 2026-12-27

The C implementation changes stock, district and customer cells directly.
SQL now stages only assigned cells when no unresolved uniqueness, CHECK
or foreign key comparison requires a whole candidate. Both paths still
check required columns and defer publication until all matches validate.
Previous values remain in the batch undo log through worker completion.

Replayed both frozen datasets for 15 paired rounds per worker count, using
the [fully prepared procedure](#fully-prepared-execution-2026-12-27).
The SQL baseline was 047b6c1. The optimized LLVM Clang reference binary
was byte-identical across both seeds and both measurements. The old and
new SQL binaries alternated order. Preparation is separate. Execution
includes worker launch and join. All 90 pairs favored the new SQL binary.
All replies, reads and final tables matched, including cold recovery of
both whole-batch transactions.

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 24.046 | 6.212 | 96,588 | 230,209 | 1,216,974 | +10.62% |
| A | 2 | 18.847 | 4.816 | 124,589 | 280,463 | 1,035,731 | +8.75% |
| A | 4 | 13.477 | 2.876 | 208,601 | 268,371 | 719,321 | +14.15% |
| B | 1 | 25.048 | 6.232 | 96,282 | 241,091 | 1,208,282 | +9.11% |
| B | 2 | 18.126 | 4.276 | 140,334 | 304,250 | 1,054,422 | +7.05% |
| B | 4 | 13.844 | 2.865 | 209,397 | 277,146 | 724,035 | +12.93% |

The paired changes use each round's baseline under the same system load.
Comparing unpaired headline rates from different runs would overstate the
improvement. Four-worker indexed C remains 3.45× and 3.46× faster.
It uses checked dense layouts and specialized indexes. SQL includes
general-purpose validation, rollback and text output. These 600-operation
replays do not measure replicated commits or official tpmC.

On seed A the one-worker allocation and growth total fell from 26,106
to 16,812. Four workers used 16,438 requests, down 36.11% from 25,730.
Requested bytes fell from 3,215,451 to 2,485,374 on four workers.
The one-worker address trace and assembly gave this breakdown.

| Allocation or growth site | Before | After |
|---|---:|---:|
| UPDATE row clone including strings | 8,200 | 700 |
| Staged whole-row hash map growth | 1,900 | 100 |
| Cell staging vector growth | 0 | 2 |
| UPDATE reply formatting | 3,600 | 3,600 |
| Mutable table version | 1,800 | 1,800 |
| Index position vectors | 5,414 | 5,414 |
| Index hash table growth | 56 | 56 |

The update path still retains memory for before-images. The one-worker
outer UPDATE reserve site requested 490,520 bytes, up from 163,072.
The full replay's net allocation volume decreased. These figures count
requested bytes, not high-water memory usage or time per call.

For 16 prepared numeric updates to rows with untouched text, allocations
fell from 2,188 / 8,364 / 32,972 at 64 / 256 / 1,024 rows to 45 for all
three sizes. Growth calls were 25 / 27 / 45. The matching traces recorded
6 / 5 / 5 system calls, all memory management. Whole-workload execution
on one worker made 24 munmap and two brk calls. Four workers recorded
214 calls including 104 futex and three clone3 entries. There were no
executable publications inside either execution interval.

## Numeric equality layouts, 2026-12-27

The C reference verifies consecutive item and stock IDs and uses a row
offset. The SQL index now verifies the entire column at its first lookup.
An exact sequence needs one mutable hit slot. Other compact integer ranges
use prefix sums and a shared array of row positions. Each bucket retains
input order. Numeric keys outside these layouts still use a hash index.
Grouped appends and broken progressions transition to growable buckets.

Using the [fully prepared procedure](#fully-prepared-execution-2026-12-27),
the new release beat d77c965 in 82 of 90 pairs. These are 15 rounds for
each seed and worker count. Each comparison alternated execution order,
used the same prior replay and optimized Clang binaries and checked every
reply, observed read and final table. Both durable whole-batch recovery
controls passed separately. The clock includes the layout check,
construction, worker launch, undo, responses and join. It excludes parsing,
binding and native compilation.

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 24.076 | 5.501 | 109,078 | 222,684 | 1,194,306 | +13.17% |
| A | 2 | 17.865 | 3.834 | 156,490 | 317,062 | 1,030,312 | +14.10% |
| A | 4 | 13.282 | 2.365 | 253,738 | 272,356 | 706,931 | +22.80% |
| B | 1 | 24.085 | 5.496 | 109,172 | 225,300 | 1,190,965 | +12.05% |
| B | 2 | 17.702 | 3.729 | 160,902 | 336,988 | 1,036,076 | +14.53% |
| B | 4 | 13.999 | 2.525 | 237,607 | 266,732 | 695,996 | +19.53% |

Indexed C was 2.79× and 2.93× faster with four workers. C also specializes
the latest and pending order indexes and writes typed results. SQL builds
text replies and supports rollback. These are adapted mixed operations per
second on one physical NUMA node, outside the replicated commit path.

On A the four-worker execution used 10,980 allocation or growth requests,
down 33.20% from 16,438. Requested bytes fell 28.94% from 2,485,374 to
1,766,062. One worker used 11,354 requests, down from 16,812. The separate
one-worker stack capture recorded six group offset buffers, six position
buffers and two growths of the index list. Previously 5,414 position
vector and 56 hash growth requests were needed in addition to the two
list growths. UPDATE reply formatting (3,600 requests) and table version
changes (1,800) remain visible in the disassembly.

A fresh prepared batch of 16 point counts includes the first index build.
At 64 / 256 / 1,024 rows, consecutive integer keys used 28 allocations
at every size, down from 98 / 292 / 1,062. With four matches per key the
corresponding counts were 30 at every size, down from 48 / 98 / 292.
Every sample also grew a buffer once. The consecutive case requested
3,201 bytes at all sizes. The grouped case required 3,849 / 5,769 /
13,449 bytes. All six syscall traces had only two munmap calls each.
Neither full warehouse execution trace published executable code.

## Exclusive table writes, 2026-12-27

Compared with 8f8e248 in 15 alternating pairs per seed and worker count.
Used the same Clang binary, datasets, CPU masks and checks as the preceding
experiment. The execution clock starts after all statements are parsed,
bound and compiled and includes worker startup and join on both sides.
These are 600 adapted mixed operations per batch, with 4,851 SQL statements
on A and 4,852 on B. The replay checks all SQL replies, reads and final
tables after timing. This is a resident execution test without durable
commit latency. The C driver uses typed results and has no SQL undo log.

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 23.294 | 5.414 | 110,827 | 243,202 | 1,216,550 | -0.74% |
| A | 2 | 18.391 | 4.158 | 144,314 | 303,833 | 1,044,579 | -0.69% |
| A | 4 | 13.340 | 2.399 | 250,107 | 263,434 | 741,486 | +0.10% |
| B | 1 | 23.814 | 5.465 | 109,785 | 246,670 | 1,204,195 | -0.79% |
| B | 2 | 18.316 | 4.171 | 143,846 | 297,262 | 1,048,051 | +0.24% |
| B | 4 | 13.326 | 2.370 | 253,153 | 267,886 | 715,032 | -1.01% |

The new SQL version won 36 of 90 pairs. The paired medians range from
−1.01% to +0.24%, so the experiment shows no consistent speedup.
Indexed C remained 2.96× and 2.82× faster at four workers. Inspection
of its optimized execute symbol found no direct allocator calls. The C
loader reserves its table storage in advance. The worker contains barrier,
mutex, yield and copy calls. Static call sites do not tell us how often
those calls ran.

On A, avoiding unnecessary table moves reduced allocation and growth
requests from 11,354 to 9,054 with one worker and from 10,980 to 9,080
with four workers. Requested bytes fell by 23.03% and 19.80% respectively.
The one-worker reduction was exactly 2,300 allocations of 184 bytes.
In the isolated 16-statement prepared UPDATE case, allocations dropped
from 45 to 29 at each of 64, 256 and 1,024 rows.

The traced one-worker execution made 24 munmap calls and one brk call.
Four workers made 109 system calls including three clone3 and eight
futex calls. Neither execution phase published machine code. Warm
single-row and all-row UPDATE loops recorded no system calls at all
three cardinalities. Counts and elapsed times come from separate runs.

The allocation stack sample matched the single-worker meter exactly.
The 1,800 UPDATE table moves and 500 INSERT table moves disappeared.
Formatting the 1,800 UPDATE replies still caused 3,600 allocation and
growth requests. The 500 INSERT replies used 1,000 and opening SELECT
result buffers used 2,551. Allocation frequency alone does not establish
how much time each operation consumes.

## Affected-row replies, 2026-12-27

The Clang reference fills typed result storage. SQL must still return the
same owned, ordered text. A single-row write now copies the final message
once. Other counts reserve room for their decimal representation and the
plural suffix. This change keeps reply creation in the execution interval.

The following medians use 15 alternating pairs against 7370ebd for each
seed and worker count. All 4,851 or 4,852 SQL statements were parsed,
bound and compiled before execution. The same 600 mixed operations ran on
each frozen dataset in Clang and SQL, with worker launch and join timed.
Setup, validation and disk persistence are outside that comparison.

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 23.090 | 5.174 | 115,958 | 227,050 | 1,264,913 | +4.38% |
| A | 2 | 16.612 | 3.515 | 170,700 | 332,717 | 1,055,702 | +3.42% |
| A | 4 | 12.679 | 2.241 | 267,759 | 259,493 | 750,416 | +2.13% |
| B | 1 | 22.982 | 5.122 | 117,153 | 235,427 | 1,265,526 | +4.11% |
| B | 2 | 16.626 | 3.543 | 169,334 | 301,219 | 1,107,704 | +2.63% |
| B | 4 | 12.700 | 2.231 | 268,985 | 279,429 | 719,128 | +2.00% |

Prepared SQL won 80 of 90 pairs. At four workers the indexed Clang
implementation remained 2.80× and 2.67× faster. These rates apply to the
adapted workload in RAM and cannot be used as tpmC. The Clang worker
writes typed results and has no SQL rollback log.

Seed A eliminated exactly 2,300 growth requests at both worker counts.
One worker fell from 9,054 total allocations and growths to 6,754. Four
workers fell from 9,080 to 6,780, down 25.33%. Requested bytes fell
1.73%. The independent prepared write probe reduced growth counts from
72 / 266 / 1,038 to 8 / 10 / 14 at 64 / 256 / 1,024 statements. These
three samples recorded 5 / 5 / 7 system calls including no executable
publication. The complete one-worker and four-worker traces recorded
25 and 130 calls with all native publications in preparation.

## Reply budget overhead, 2026-12-27

The service enforces an output byte limit. Embedded replay has no limit,
but both paths use the same checked text writer. Relative to c5415f8 the
new version won 22 of 90 alternating pairs with the same inputs, verified
replies, reads, final tables, CPU masks and optimized Clang binaries.
All SQL plans were executable before timing. These are medians of 15
runs per seed and worker count, including launch and join on both sides.

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 24.115 | 5.200 | 115,384 | 229,416 | 1,219,996 | -1.38% |
| A | 2 | 18.585 | 3.987 | 150,479 | 326,120 | 1,056,820 | -1.22% |
| A | 4 | 13.370 | 2.312 | 259,564 | 263,886 | 730,917 | -1.22% |
| B | 1 | 23.717 | 5.171 | 116,024 | 237,759 | 1,249,628 | -1.14% |
| B | 2 | 18.551 | 4.060 | 147,766 | 286,423 | 1,092,626 | -0.86% |
| B | 4 | 13.429 | 2.469 | 243,047 | 281,034 | 717,010 | -1.55% |

The allocation and growth counts stayed at 6,754 and 6,780 for one
and four workers on A. The measured execution phases published no code.
At 1,024 rows the separate single-column formatting sample rose from
28.06 to 33.07 microseconds per statement across the two runs. The
optimized general formatter now calls ReplyText::field inside the loop.
This comparison is a diagnostic. It cannot attribute all elapsed time
changes to that call. Restoring an unchecked path for unlimited embedded
outputs is an optimization candidate. Preserve all HA limits and exact
output when testing it. These adapted volatile operations exclude the
durable service and cannot be converted into tpmC.

A follow-up using 15 alternating pairs of the original uninstrumented
row probes on CPU 2 found the 1,024-row formatting case slower in 14
pairs, with a median 14.37% increase in elapsed time. The 1,024-row
prepared projection took 3.30% longer in paired samples.

For a separate scheduling diagnostic, split each trace by its one target
table, retain the statement order within each table and prepare each
group fully before timing. Run these groups serially on CPU 2 and restore
the original reply order before comparing all replies, reads and final
tables. The medians below come from 15 verified runs per seed. Isolated
group timings include their own partition setup and do not predict
parallel wall time.

| Table | A statements | A µs | B statements | B µs |
|---|---:|---:|---:|---:|
| STOCK | 2,100 | 1,268 | 2,100 | 1,210 |
| ORDER_LINE | 351 | 1,067 | 352 | 1,030 |
| ORDERS | 500 | 1,030 | 500 | 992 |
| CUSTOMER | 300 | 618 | 300 | 595 |
| ITEM | 1,000 | 459 | 1,000 | 442 |
| DISTRICT | 400 | 301 | 400 | 287 |
| WAREHOUSE | 100 | 95 | 100 | 91 |
| HISTORY | 100 | 30 | 100 | 29 |

## Embedded result writers, 2026-12-27

Ran 15 alternating pairs against da447e6 at each worker count on one
physical node. Each run executes 600 mixed operations on the same nine
in-memory tables. Seed A has 4,851 SQL statements and B has 4,852.
Parsing, binding and JIT compilation finish before the timer. The
single-use plan must report every statement prebound. Both execution
times include worker launch and join. Index construction on first SQL
access is timed. The C program prepares its specialized indexes separately
in about 28 µs, uses typed results and omits SQL rollback support.

The same Clang 21.1.8 binaries use -O3, -DNDEBUG, native CPU and tuning,
full LTO and profile feedback. CPU masks were 2, 2–3 and 2–5. Throughput
is the median in mixed operations per second. The last column uses
the median within-pair change in SQL throughput. These volatile results
are specific to this workload and cannot be reported as audited tpmC.

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 23.853 | 5.171 | 116,031 | 228,782 | 1,238,265 | +0.97% |
| A | 2 | 18.476 | 4.040 | 148,508 | 308,919 | 1,020,068 | +1.31% |
| A | 4 | 13.392 | 2.483 | 241,664 | 267,342 | 725,013 | +3.91% |
| B | 1 | 24.230 | 5.347 | 112,202 | 230,180 | 1,159,931 | -1.85% |
| B | 2 | 18.518 | 4.125 | 145,455 | 288,000 | 1,059,633 | -0.99% |
| B | 4 | 13.382 | 2.579 | 232,679 | 249,994 | 709,989 | -3.32% |

SQL improved in 41 of 90 pairs. There was no consistent warehouse
throughput gain. With four workers indexed C was 3.00× and 3.05× faster.
All SQL replies, canonical reads and final tables were checked separately
from timing. The C results matched the canonical reads and final tables.

Replaying the equality keys against the initial rows and inserts gives
a further diagnostic. ORDER_LINE probes on A admit 7,545 positions for
755 full-key matches. B admits 7,600 for 760. The ORDERS district probes
alone admit 21,971 and 21,954 positions before checking pending status.
These counts describe the access path. They do not measure CPU time.

On A, the separate allocation probe recorded 6,700 allocations and 54
growth requests at one worker, 6,728 and 52 at four. Of the 6,754
single-worker requests, 2,551 started SELECT replies and 2,300 built
affected-row replies. These are per statement. The 16 prepared
1,024-row projections used 28 allocations and 9 growth requests in
total. The same projections made only two munmap calls. The execution
trace for all 4,851 statements showed 24 munmap calls and one brk on
one worker, and 142 calls including thread setup and synchronization
on four. Neither run published executable code after preparation.

Separate uninstrumented CPU 2 probes used 15 alternating pairs at 1,024
rows. Prepared projection fell from 83.29 to 76.02 µs per statement,
an 8.83% paired reduction, faster in all 15 pairs. Isolated formatting
of already materialized numbers rose from 32.38 to 34.33 µs, a 5.13%
paired regression in 12 of 15 pairs. Against c5415f8, before the HA
budget, the corresponding paired changes were −3.96% and +26.93%.
The latter still needs work. The isolated formatter does not execute
a prepared query and does not enter the C comparison.

## Ordered equality groups, 2026-12-27

The indexed C reference keeps a queue of undelivered order positions.
For SQL, a single-key FETCH FIRST 1 can use the first matching position
if the current equality group is already in the requested order. This
proof reads every sort key, including the keys of rows that later fail
the filter. It saves predicate calls and ranking work. A write can
change sort order, so every invocation checks its current inputs.

The investigation used a separate instrumented copy of the SQL engine
and the original replay verifier, with nine single-worker runs per seed
on CPU 2. The timer around each already bound native statement excludes
trace output. A nested timer records first index construction. On A the
100 district lookups spent 40.51 µs building the index and 640.51 µs
elsewhere within the calls. B used 39.91 µs and 604.09 µs. The first
ORDER_LINE index took 417.47 µs on A and 404.54 µs on B. These diagnostic
times include timer overhead and are separate from the comparison.

For the uninstrumented comparison, every SQL statement was bound and
compiled before execution. Both SQL and the frozen Clang C programs
include worker launch and join. Each row uses 15 alternating pairs on
the same dataset, workers and CPU masks as the preceding comparison.
The change column compares SQL with bd67d3d within each pair. A and B
each cover 600 mixed operations. See the preceding section for C's
specialized setup and result differences.

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 24.040 | 4.867 | 123,283 | 239,799 | 1,193,222 | +8.50% |
| A | 2 | 18.468 | 3.217 | 186,531 | 298,945 | 1,046,087 | +13.15% |
| A | 4 | 13.308 | 2.140 | 280,415 | 274,229 | 715,937 | +9.20% |
| B | 1 | 24.020 | 4.860 | 123,457 | 233,539 | 1,166,832 | +9.30% |
| B | 2 | 18.812 | 3.558 | 168,641 | 276,464 | 1,032,239 | +14.56% |
| B | 4 | 14.018 | 2.185 | 274,545 | 284,814 | 701,225 | +13.28% |

SQL won 81 of 90 pairs. Four workers gained 9.20% on A and 13.28% on
B. Indexed C still achieved 2.55 times the prepared SQL throughput on
each seed. These are in-memory execution measurements. No commit,
replication or crash-recovery cost is included.

The separate allocation trace counted 6,750 allocation and growth calls
for one worker and 6,775 for four. This is four and five fewer than
the preceding revision. The syscall samples showed 25 and 109 calls
respectively with no executable publication during execution. Worker
startup and synchronization vary from run to run.

In 15 paired CPU 2 row probes at 1,024 rows, the unindexed prepared
first-row query changed by −0.17% elapsed time. The prepared projection
took 4.79% longer, while standalone materialized formatting took 6.08%
less time. Those cases do not qualify for the ordered group shortcut.
The result-formatting work in I12 remains open.

After the change, subtracting the native iterator's unconsumed positions
gave 2,855 evaluations on A and 2,965 on B, matching the independent
reconstruction from starting orders, additions and delivered IDs. This
is down 87.01% and 86.49% from 21,971 and 21,954. The diagnostic median
time for 100 calls outside index construction fell from 640.51 to 189.12
µs on A and 604.09 to 169.60 µs on B. Index construction still cost
40.37 and 39.13 µs.

## Integer result conversion, 2026-12-27

A test writer counted 218 general formatting calls across signed
integer boundaries, exact whole floats and SELECT headers. Converting
digits through itoa's stack buffer removed all 218 calls. The five
control cases, including negative zero, still entered standard floating
formatting. The release and debug SQL clients produced exactly the
80,468 bytes expected for 1,554 independently formatted values.

The following comparison repeats the two frozen 600-operation traces.
The same Clang C binaries use native tuning, -O3, full LTO and profile
feedback. The SQL clock starts after all 4,851 or 4,852 statements
are fully bound and native kernels are ready. Both execution intervals
include worker launch and join. Timing excludes canonical verification.
Each row uses 15 alternating pairs with the preceding 4d619e4 SQL
implementation on the same CPU mask. Rates are volatile mixed operations
per second, outside the durable recovery tests.

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 23.872 | 4.649 | 129,071 | 240,941 | 1,203,094 | +2.78% |
| A | 2 | 18.536 | 3.411 | 175,919 | 305,358 | 1,031,117 | +2.46% |
| A | 4 | 13.417 | 2.128 | 281,949 | 276,790 | 708,332 | +2.20% |
| B | 1 | 23.875 | 4.696 | 127,777 | 245,943 | 1,197,873 | +2.72% |
| B | 2 | 17.653 | 3.137 | 191,268 | 332,838 | 1,048,410 | +1.93% |
| B | 4 | 13.102 | 2.125 | 282,316 | 280,886 | 733,510 | +0.82% |

The current SQL execution won 78 of 90 pairs across the two traces
and three worker counts. Both four-worker rates narrowly exceeded
the scan-based C variant in these samples. The hand-indexed C worker
was still 2.51× faster on A and 2.60× faster on B. Its indexes are
prepared separately, it produces typed results and it does not provide
the SQL engine's rollback semantics.

Seed A had 6,750 allocation and growth requests with one worker and
6,775 with four, unchanged from the previous release. strace recorded
25 and 133 syscalls including worker management. No native code was
published within either timed execution phase.

Separate CPU 2 row tests used 15 alternating pairs per baseline with
1,024 rows. The first two time columns are median microseconds per
materialized result. The last two are median within-pair elapsed time
changes. All 15 pairs improved for each operation and baseline.

| Prior SQL revision | Prior format µs | Current format µs | Format change | Prepared projection change |
|---|---:|---:|---:|---:|
| 4d619e4, ordered groups | 32.253 | 9.392 | −70.43% | −31.45% |
| da447e6, checked writer | 32.345 | 9.224 | −72.16% | −33.57% |
| c5415f8, before byte limits | 26.211 | 8.946 | −65.67% | −31.41% |

The first-row query on the unindexed fixture changed by +0.21% against
4d619e4. It emits only one row. The improvement measured here applies
to the numeric formatting and projection cases.

For the combined change, reran bd67d3d and the current binary directly
in 15 alternating four-worker pairs per seed, verifying fixture identity,
all replies, reads and nine final tables. On A the two medians were
261,503 and 279,470 operations/s with a paired change of +5.81%. On B
they were 266,049 and 281,364 with a paired change of +5.77%. Each seed
improved in 14 of 15 pairs. Use these direct pairs for the cumulative
change. Individual runs have different baselines and should not be added.

## Dense two-column equality groups, 2026-12-27

The indexed Clang reference locates customers by district and ID and
order lines by order position. The SQL engine now uses the first two
distinct numeric equalities when their observed coordinate ranges are
compact. Every hit still runs the original predicate. SQL builds its
index on first execution. The specialized C program prepares its indexes
separately. SQL also constructs textual replies and maintains rollback
state.

A separate diagnostic alternated nine runs of each version per seed on
CPU 2, timing each already prepared native call and its index construction
before logging. Every read, SQL reply and final table had to match. The
counts below are the candidates presented to native predicates.

| Work per trace | A before | A after | B before | B after |
|---|---:|---:|---:|---:|
| ORDER_LINE reads | 2,545 | 255 | 2,600 | 260 |
| ORDER_LINE updates | 5,000 | 500 | 5,000 | 500 |
| CUSTOMER reads and updates | 3,000 | 300 | 3,000 | 300 |
| ORDERS updates | 1,000 | 100 | 1,000 | 100 |
| ORDERS by customer | 653 | 65 | 718 | 64 |

The first ORDER_LINE index build took 408.12 and 405.45 µs before
and 406.13 and 400.68 µs after. Construction remains expensive. The
sum of the separate read and update medians outside construction fell
from 587.19 to 256.40 µs on A and 590.82 to 261.91 µs on B. The paired
diagnostic is more useful than the earlier unpaired cold samples of
618 and 643 µs, which ran under different host load.

The uninstrumented runs below repeat the same 600 mixed
operations and include worker launch and join. Both Clang binaries
are byte-identical to the earlier optimized C comparison. The prepared
SQL timer starts after parsing, binding and compilation of every
statement. Each row uses 15 alternating pairs with 5a77882. Replays
verify all replies, reads and nine final tables outside the clock.
The initial run used the established CPU masks 2, 2–3 and 2–5.

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 29.569 | 4.917 | 122,022 | 194,374 | 958,399 | +18.89% |
| A | 2 | 23.668 | 3.875 | 154,844 | 210,231 | 804,102 | +9.63% |
| A | 4 | 17.283 | 3.086 | 194,445 | 247,625 | 697,575 | +9.23% |
| B | 1 | 30.444 | 5.598 | 107,175 | 171,052 | 848,958 | +11.31% |
| B | 2 | 20.462 | 3.488 | 172,017 | 241,224 | 835,409 | +24.13% |
| B | 4 | 17.966 | 3.445 | 174,170 | 251,873 | 685,283 | -3.15% |

The initial run won 70 of 90 SQL pairs. Its four-worker gain differed
by seed in both size and sign. A later five-second mpstat sample
observed 8–31% utilization on the original four logical CPUs, with
additional sibling activity. This suggests variable load. It cannot establish
the interference during any specific timed run.

An independent allocation probe on A counted 6,754 allocation and
growth requests on one worker and 6,779 on four. Each increased by
four, with 201,448 and 201,608 additional requested bytes respectively.
This includes temporary coordinate vectors and changed sizes of index
directories. Requested bytes are cumulative and do not measure peak RSS.
strace saw 26 and 192 calls during execution including worker management,
with no executable publication.

For a control, a second run interleaved the original CPU masks with
44, 44–45 and 44–47. Those four cores share one L3 cache. Their group
was chosen before timing by the lowest total sampled activity across
all four cores and their SMT siblings. The original four cores cross
an L3 boundary. Neither configuration reserves CPUs exclusively.
Each mask, seed and worker count again has 15 alternating pairs.

**Repeated original masks**

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 24.222 | 4.096 | 146,486 | 216,806 | 1,200,951 | +14.13% |
| A | 2 | 17.561 | 2.667 | 224,989 | 276,850 | 1,016,281 | +15.44% |
| A | 4 | 13.407 | 1.778 | 337,411 | 251,517 | 757,736 | +19.67% |
| B | 1 | 24.487 | 4.119 | 145,679 | 229,560 | 1,203,316 | +14.27% |
| B | 2 | 17.591 | 2.673 | 224,467 | 300,447 | 1,068,085 | +15.27% |
| B | 4 | 13.288 | 1.775 | 338,059 | 286,810 | 721,172 | +20.51% |

**Single-cache masks**

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 24.050 | 4.047 | 148,263 | 221,980 | 1,224,350 | +14.94% |
| A | 2 | 17.342 | 2.646 | 226,746 | 258,664 | 1,042,318 | +15.80% |
| A | 4 | 13.049 | 1.768 | 339,342 | 314,338 | 950,093 | +18.28% |
| B | 1 | 24.062 | 4.054 | 147,993 | 223,453 | 1,210,075 | +15.20% |
| B | 2 | 17.283 | 2.647 | 226,705 | 288,927 | 1,028,110 | +15.77% |
| B | 4 | 12.724 | 1.754 | 342,016 | 291,162 | 886,101 | +19.92% |

The original masks won 88 of 90 rerun pairs and the single-cache masks
won 90 of 90. In this control, the four-worker gains were 18.28–20.51%.
The initial mixed result remains relevant when the host is busy. The
C results are also sensitive to placement. The measured four-worker
rates are for volatile adapted traces and cannot establish published
TPC-C throughput, replicated commit cost or physical NUMA scaling.

## Signed literals in prepared INSERT, 2026-12-27

M39ab extends the input accepted by strict preparation. It does not
change the warehouse trace. All 4,851 statements on A and 4,852 on B
were bound before execution. Each SQL rate below uses 600 mixed
operations divided by the time in a single call to the prepared plan.
Preparation has a separate clock. The [execution boundaries](#fully-prepared-execution-2026-12-27)
are unchanged for SQL and the Clang 21.1.8 PGO binary. Indexed C
builds its initial indexes before worker launch. SQL charges first-use
index construction to execution. Exact result checks run afterward.

Each row gives medians of 15 alternating rounds on the original CPU
masks. Paired changes compare prepared SQL execution against edc472a.

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 25.503 | 4.742 | 126,527 | 221,866 | 1,092,896 | +0.62% |
| A | 2 | 22.296 | 3.757 | 159,720 | 255,755 | 800,391 | -0.13% |
| A | 4 | 16.330 | 2.551 | 235,227 | 235,166 | 692,251 | -2.61% |
| B | 1 | 24.834 | 4.376 | 137,096 | 233,110 | 1,161,917 | +1.79% |
| B | 2 | 19.936 | 3.143 | 190,886 | 285,474 | 949,595 | +2.07% |
| B | 4 | 16.168 | 2.519 | 238,171 | 263,046 | 696,283 | -8.42% |

Separate profiling on A saw 6,754 allocation and growth requests and
26 system calls on one worker. Four workers used 6,779 requests and
111 system calls including thread management. No executable pages
were published inside either execution interval. These counts include
reply ownership and cleanup. They do not imply a syscall per row.

The prepared reply probe uses a positive sign on each inserted key and
a negative quantity. At 64, 256 and 1,024 statements it measured 78,
270 and 1,038 allocations, 8, 10 and 14 growth requests and 5, 5 and 7
system calls respectively. The individual SQL replies still allocate.
In contrast, 16 prepared projections allocated 28 buffers and made
two system calls at every size from 64 to 1,024 rows. Their growth
requests rose from five to nine. No timing uses allocation or syscall
instrumentation.

A separate one-worker allocation trace attributed 2,551 requests to
SELECT headers and 2,300 to affected-row responses. Together these
accounted for 4,851 of 6,754 requests (71.82%) and 210,173 of 1,589,254
requested bytes (13.22%). The 48 requests in Update::execute accounted
for 490,520 bytes, and 18 in lookup_index for 384,288 bytes. These
counts distinguish frequent small requests from larger growing buffers.
They do not measure the percentage of time spent in those functions.

After the recovery suite finished, the same two CPU placements as in
M39aa were interleaved. The four-worker results follow. Worker launch
through join is included in C execution. Neither rate includes preparation.

| CPUs | Seed | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---|---:|---:|---:|---:|---:|---:|
| 2–5 | A | 13.156 | 1.771 | 338,779 | 265,944 | 709,860 | +0.87% |
| 2–5 | B | 13.015 | 1.761 | 340,698 | 268,760 | 722,676 | -0.09% |
| 44–47 | A | 12.342 | 1.755 | 341,959 | 292,505 | 938,154 | +0.48% |
| 44–47 | B | 12.234 | 1.742 | 344,407 | 334,650 | 965,454 | +1.06% |

SQL won 60 of 90 pairs on the original masks and 66 of 90 on the
single-cache masks across worker counts. The four-worker changes in
this repeat were between -0.09% and +1.06%. The initial run was slower
and had materially different paired changes. There is no consistent
four-worker speedup attributable to signed literals. The repeated
indexed C medians were 2.10–2.80 times the prepared SQL rates.
These are volatile adapted workloads, not audited TPC-C results.

## Native wide integer handling, 2026-12-27

M39ab1 checks integer widths before a floating kernel can use a literal
or row cell. Tables, requests, the optimized Clang reference, and all
expected outputs stayed identical to 401cbff. Each process validated its
initial database, every read, and the final database. SQL also compared
the complete reply stream. Preparation bound all 4,851 or 4,852 statements
and published both native paths before execution. The [timing rules](#fully-prepared-execution-2026-12-27)
remain in effect. Rates use 600 mixed operations per execution. The
initial comparison used 15 alternating rounds each on 2, 2–3 and 2–5.

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 24.652 | 4.023 | 149,155 | 234,475 | 1,177,082 | -0.17% |
| A | 2 | 18.853 | 2.992 | 200,526 | 277,226 | 1,000,839 | -0.18% |
| A | 4 | 13.805 | 1.804 | 332,535 | 288,070 | 718,013 | +0.34% |
| B | 1 | 24.119 | 4.009 | 149,652 | 223,520 | 1,188,787 | +0.39% |
| B | 2 | 19.207 | 3.001 | 199,910 | 356,464 | 983,304 | -0.86% |
| B | 4 | 13.801 | 1.947 | 308,151 | 265,278 | 724,449 | -0.64% |

The updated engine won 38 of 90 pairs, with paired median changes from
−0.86% to +0.39%. This is a correctness change. Neither speedup nor
performance equivalence is established. Indexed C was 2.16 and 2.35
times faster on four workers. C uses a fixed schema and typed results.
SQL still builds version-specific indexes during execution, performs
transactional checks and formats every reply. These volatile timings
do not measure durable commit latency or audited TPC-C throughput.

The separate allocator trace for A saw the same 6,754 and 6,779
allocation and growth requests as the prior build. Of the 6,754
requests on a single worker, 2,551 originated in SELECT header
reservation and 2,300 in the mutation reply writer. No executable
publication occurred during execution. The one-worker syscall sample
had 26 entries. The four-worker sample had 154, including 62 futex
calls. Three were thread joins. The other 59 targeted two addresses.
Syscall counts alone cannot identify the owner or cost of those waits.

A separate stack collection on A used `strace -f -k -e trace=futex,write`
on the unmetered cost runner with four workers. The execution markers
enclosed 20 futex entries. The 19 private lock stacks led to glibc
allocation or release. Eight led to __libc_malloc2, nine to
_int_free_chunk, one to __realloc and one to thread arena cleanup.
The other stack led to a thread join. Tracing perturbs scheduling,
so these counts describe this sample only. They motivate measuring
allocator traffic before changing application synchronization.

At 1,024 input rows, the unmetered prepared projection took 54,604 ns
per statement versus 56,416 ns in the baseline. The descending first-row
probe took 35,008 ns versus 32,799 ns. It slowed in all 15 pairs with a
median paired increase of 6.15%. [I15](oracle-rust-issues.md#i15--ordered-first-row-timing-after-wide-integer-checks-m39ab1)
tracks the regression separately from correctness. Other paired changes
for dense lookup, grouped lookup and update were within 0.55%.

The same two CPU placements as in M39ab were interleaved after the
other checks. Each placement used 15 alternating pairs. The first
group crosses an L3 boundary and the second shares an L3 cache.
The host is shared. This comparison alone cannot isolate cache costs.

| CPUs | Seed | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---|---:|---:|---:|---:|---:|---:|
| 2–5 | A | 13.350 | 1.795 | 334,326 | 260,252 | 723,950 | -2.05% |
| 2–5 | B | 15.418 | 2.023 | 296,608 | 252,541 | 707,019 | +1.99% |
| 44–47 | A | 12.542 | 1.755 | 341,838 | 283,604 | 946,487 | -1.18% |
| 44–47 | B | 12.482 | 1.764 | 340,146 | 324,296 | 954,557 | +0.35% |

## Pooled prepared batch replies, 2026-12-27

M39ab2a compares the previous owned reply path at 728d127 with
`Batch::execute_into`. Both use the same 600-request resident trace,
SQL bytes, literal values and frozen Clang C binaries with full LTO,
native tuning and profile optimization. This is a TPC-C-derived replay,
not audited tpmC. SQL preparation includes routing each output to its
worker. The execution timer includes starting the workers, first-use
allocation, SQL formatting, gathering reply views and joining workers.
It excludes the subsequent byte comparison. C prepares its application
indexes first and emits its validation files after timing. It does not
perform SQL formatting, undo or durable commit. Both implementations
must reproduce all canonical reads and the final database. SQL also
matches the old replies byte for byte. No plan or transaction is warmed
on the timed dataset.

Medians of 15 alternating pairs per configuration, CPUs 2, 2–3 and
2–5. Paired change uses the median within-pair throughput ratio against
the previous SQL executable. The new path won 84 of 90 pairs.

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 24.053 | 3.552 | 168,940 | 239,574 | 1,216,829 | +9.96% |
| A | 2 | 18.847 | 2.716 | 220,875 | 300,569 | 1,036,961 | +10.11% |
| A | 4 | 13.666 | 1.502 | 399,377 | 265,771 | 724,816 | +16.78% |
| B | 1 | 24.105 | 3.641 | 164,788 | 240,749 | 1,194,953 | +10.71% |
| B | 2 | 18.748 | 2.734 | 219,475 | 281,153 | 1,027,656 | +10.83% |
| B | 4 | 13.599 | 1.555 | 385,866 | 272,140 | 740,447 | +17.92% |

The second pass interleaved two placements and used 15 pairs per
configuration again. These are the four-worker results. The first group
crosses an L3 boundary, the second shares L3. Both are on one physical
NUMA node. The host denied access to hardware cache counters. Placement
alone cannot identify the cause of a timing change.

| CPUs | Seed | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---|---:|---:|---:|---:|
| 2–5 | A | 398,525 | 264,972 | 739,577 | +18.32% |
| 2–5 | B | 387,526 | 242,391 | 711,663 | +14.44% |
| 44–47 | A | 412,661 | 309,204 | 948,851 | +19.45% |
| 44–47 | B | 412,360 | 318,801 | 877,432 | +21.32% |

### Allocation, copying and locks

Run `tests/benchmark/tpcc/costs.sh` with the verified trace directory.
Allocation counts below include growth calls. Requested bytes sum
allocation requests including each new capacity, not peak live memory.
The two mixed rows are seed A with 4,851 statements.

| Execution | Previous calls | Current calls | Previous requested bytes | Current requested bytes |
|---|---:|---:|---:|---:|
| Mixed, one worker | 6,754 | 1,903 | 1,589,254 | 1,340,465 |
| Mixed, four workers | 6,779 | 1,933 | 1,591,650 | 1,490,821 |
| 16 × 1,024 rows projected, cold | 37 | 26 | 805,169 | 1,542,963 |
| Same projection, reused storage | — | 18 | — | 17,329 |
| Copy those replies to owned strings | — | 17 | — | 687,632 |

The separate 1,024-statement write probe fell from 1,038 to 15 fresh
allocations plus 13 growth calls. The prepared mix no longer allocates
a String at each direct read or mutation. Stack attribution still shows
802 allocation or growth calls under mutation code, 800 in scalar
expressions and 200 in unique-key discovery. A separate five-pair
`strace -f -k` run on CPUs 2–5 saw median private futex calls fall from
23 to 6. Stacks led to allocator operations including thread teardown.
Counts vary with scheduling. The remaining joins and the HA publication
mutex have different purposes. No generated code was published inside
the measured execution interval.

A separate linker probe wrapped memcpy, memmove and memset and counted
Rust zeroed allocations. It excludes inlined stores and internal libc
copies. Before and after, one worker made 36,616 visible memcpy calls
for 4,486,219 bytes, 891 memset calls for 4,458 bytes and ten zeroed
allocations for 209,568 bytes. The 16 large SELECTs used a single
20-byte memset, even on the old path. Reuse eliminated reply allocation
without reducing these visible copies. Making the owned strings added
18 visible memcpy calls for 687,608 bytes. The HA server instead sent
the header, slices and separators with writev. A live fragmented-read
test verified three 1,541,375-byte responses with short replies between
them and observed 16 writev calls across the connection. This avoids
the joined application buffer. It makes no claim about kernel copies.

### Isolated timing checks

At 1,024 rows, median nanoseconds per statement from 15 alternating
pairs in the unmetered row runner on CPU 2 were 54,425 for the old
projection, 55,460 cold, 54,450 reused and another 1,333 for an owned
copy. The new cold buffer requests more total bytes as it grows. The
first-row time was 35,063 versus 34,912 ns, which does not resolve I15
against the earlier integer baseline. The large UPDATE was 55,350
versus 57,801 ns. Across that run and two reruns on CPUs 2 and 44,
paired cold projection time increased 1.04–3.46% and UPDATE time
increased 4.11–4.77%. The 1,024 mixed write probe changed by less than
0.2% each time. I16 tracks the two repeatable isolated regressions.

## Local batch transport and NIC receive assessment, 2026-12-27

In the live M39ab4a probe, all eight complete batch bodies (54 to
6,912 bytes) arrived with their headers in the existing 8 KiB socket
reader. The old helper always copied the body into an owned String.
The new handler validates UTF-8 on the exact received slice, lends it
to the batch callback and advances only after it returns. When a
request spans reads it assembles the bytes in reusable session storage
and validates the complete body. It releases input capacity over 1 MiB
after the request. This threshold is independent of the 16 MiB request
limit and the idle reply pool limit.

The old client sent a 2,700-byte request with six sendto calls. The
new client used one writev with 14 header bytes and 2,700 SQL bytes.
This was observed with strace against private HA instances in both
builds. Short writes may need more calls. The server still parses
statements, allocates tokens and formats text. The prepared resident
replay does not include the network protocol.

### Kernel paths

Read-only checks used the running 7.0.0-56-generic configuration,
ethtool ring and queue queries and generic netlink NETDEV_CMD_DEV_GET.
The source references are upstream Linux v7.0. Distribution patches
were not audited.

| Path | Feasibility |
|---|---|
| Local Unix stream | The normal [send and receive actors](https://github.com/torvalds/linux/blob/v7.0/net/unix/af_unix.c#L2312-L2325) use socket buffers. The [read actor](https://github.com/torvalds/linux/blob/v7.0/net/unix/af_unix.c#L2935-L2944) copies to the destination iterator. Vectors avoid application concatenation. They do not bypass the kernel copies. |
| Ordinary TCP | The [TCP receive loop](https://github.com/torvalds/linux/blob/v7.0/net/ipv4/tcp.c#L2715) copies into the destination iterator. readv can scatter to several buffers. The separate [TCP page mapping path](https://github.com/torvalds/linux/blob/v7.0/net/ipv4/tcp.c#L2177-L2220) requires eligible page fragments and unaligned bytes need handling. |
| TCP with io_uring ZC Rx | The kernel has CONFIG_IO_URING_ZCRX. [Hardware prerequisites](https://docs.kernel.org/networking/iou-zcrx.html) include TCP header/data split, steering and RSS. [Receive code](https://github.com/torvalds/linux/blob/v7.0/io_uring/zcrx.c#L1263-L1280) returns references to eligible queue fragments and copies other fragments. The wired igb interface has two combined queues and RSS, but ethtool reports TCP data split unavailable. |
| AF_XDP | The [igb driver](https://github.com/torvalds/linux/blob/v7.0/drivers/net/ethernet/intel/igb/igb_main.c#L3153-L3154) advertises XSK zero-copy. The live wired adapter returned XDP features 0xb, RX_SG false and ZC_MAX_SEGS 1. This allows a single zero-copy segment per packet. It lacks [multi-buffer zero-copy](https://docs.kernel.org/networking/af_xdp.html#multi-buffer-support). AF_XDP supplies raw packets and would require a separate transport design. |

The SQL server uses Unix streams. The TCP listener currently answers
TNS CONNECT only. No interface, kernel or queue setting was changed.
For very large local results a possible opt-in transport is a
[sealed memfd](https://man7.org/linux/man-pages/man2/memfd_create.2.html)
passed with [SCM_RIGHTS](https://man7.org/linux/man-pages/man7/unix.7.html).
The producer would have to write directly to the mapped area. Copying
a finished String there would add a pass. Validate size, offsets and
seals, scope descriptors to each client and bound outstanding mappings
until disconnect. Measure descriptor and mapping costs against the
current stream first. This assessment preceded the opt-in M39ab5b implementation below.

## Fused unordered projection, 2026-12-27

M39ab2b.1 uses the same verified inputs and C executables as the
[pooled reply comparison](#pooled-prepared-batch-replies-2026-12-27).
Each trace has 600 requests, comprising 4,851 SQL statements on A and
4,852 on B. The C controls use Clang with native tuning, full LTO and
profile optimization. SQL preparation and C index construction precede
the timed execution. Both validate all reads and nine final tables.
Only SQL includes text formatting and undo. These are volatile mixed
requests per second on a TPC-C-derived trace. Durable recovery is tested
separately. This workload does not measure audited tpmC.

Each group below uses 15 alternating pairs against the 8eb7775 SQL
executable. The last column is the median change within pairs, which
can differ from the change between the two medians. First group on
CPUs 2, 2–3 and 2–5, then interleaved repeats there and on 44, 44–45
and 44–47. The last four CPUs share one last-level cache.

| Seed | Workers | SQL prepare ms | SQL execute ms | Prepared SQL ops/s | C scan ops/s | Indexed C ops/s | Paired SQL change |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 25.271 | 4.065 | 147,588 | 210,797 | 1,051,971 | +1.85% |
| A | 2 | 20.437 | 3.046 | 196,971 | 280,728 | 850,611 | -1.30% |
| A | 4 | 14.690 | 1.689 | 355,307 | 259,590 | 707,173 | +4.22% |
| B | 1 | 24.740 | 3.964 | 151,381 | 224,184 | 1,113,611 | +0.59% |
| B | 2 | 19.410 | 2.724 | 220,231 | 318,401 | 906,670 | +2.27% |
| B | 4 | 13.315 | 1.594 | 376,484 | 271,369 | 710,807 | +6.73% |
| A | 1 | 24.462 | 3.640 | 164,827 | 217,278 | 1,189,707 | -0.07% |
| A | 2 | 17.589 | 2.395 | 250,481 | 267,111 | 1,021,511 | +1.84% |
| A | 4 | 13.192 | 1.493 | 401,819 | 262,988 | 737,465 | +1.82% |
| B | 1 | 24.228 | 3.654 | 164,222 | 225,673 | 1,189,494 | +0.92% |
| B | 2 | 17.651 | 2.434 | 246,495 | 310,735 | 1,045,498 | +0.82% |
| B | 4 | 13.305 | 1.478 | 405,970 | 254,412 | 732,960 | +2.86% |
| A | 1 | 23.844 | 3.606 | 166,388 | 227,621 | 1,220,651 | +0.04% |
| A | 2 | 17.131 | 2.376 | 252,510 | 296,292 | 1,016,949 | +1.39% |
| A | 4 | 12.401 | 1.475 | 406,906 | 284,225 | 894,087 | -0.77% |
| B | 1 | 24.283 | 3.700 | 162,150 | 230,123 | 1,186,829 | +0.25% |
| B | 2 | 17.393 | 2.412 | 248,720 | 307,748 | 987,437 | +1.04% |
| B | 4 | 12.564 | 1.457 | 411,726 | 311,316 | 843,475 | +0.02% |

The new build won 171 of 270 pairs. On four workers indexed C still
ran 1.81–2.20 times as fast. The first gains of 4.22% and 6.73% were
smaller on repeat, with nearly flat results on the shared cache.
Placement, clock speed and other work on this host were not isolated.

Unordered direct projections now write hits in the generated scan.
The first build still entered a terminal callback and called the
iterator indirectly. A site counter and disassembly confirmed both.
The retained build uses one callback per candidate or one on empty
input. The sampled candidate body has no indirect call. The upper
bound on the count reserves enough decimal digits. Patching the
rightmost digits and advancing the visible start leaves all fields
in place. Ordered projections still require their positions.

On 16 full projections of 1,024 rows each, cold allocation requests
fell from 26 to 17 and cumulative bytes from 1,542,963 to 1,526,771.
Warm bytes fell from 17,329 to 977, with no reallocations. The linker
probe counted one memset for 20 bytes across the 16 statements,
down from 17 for 68 bytes in the first fused version. It cannot see
inlined stores. The warm syscall trace showed two munmap calls in
total. Text conversion and field copies remain. On mixed A with one
worker the 1,903 allocation requests now total 1,379,305 bytes, up
38,840 bytes. The second endpoint costs 8 bytes per statement, or
38,808 bytes on A. The execution trace showed 24 munmap calls.

### Scratch row validity probe

Run the independent CPU probe from the repository root after a release
library build. Set TRACE to a verified fixture directory with load.sql.

```sh
rustc --edition=2021 -O tests/benchmark/tpcc/row_layout.rs \
  -L dependency=target/release/deps --extern oracle_rust=target/release/liboracle_rust.rlib \
  -o work/row-layout
tool="$PWD/work/row-layout"
(cd "$TRACE" && taskset -c 2 "$tool")
```

The probe borrows cells from 1,000 STOCK rows with 17 non-NULL columns.
It repeats column positions for wider shapes. Each sample resets, fills
and consumes one scratch row 20,000 times. Reported values are median
ns/row across 11 rounds with reversed case order. Checks compare cell
addresses and consumption sums. At 64 columns, nullable references use
512 bytes. A leading mask and references use 520 bytes. Reset alone
took 4.95 versus 0.76 ns on CPU 2.

| 64 columns, CPU 2 | Nullable references | Dynamic mask, scan all | Dynamic mask, visit set bits | Known mask, visit set bits |
|---|---:|---:|---:|---:|
| Dense | 129.88 | 136.42 | 142.26 | 125.76 |
| One in eight | 38.68 | 39.69 | 23.24 | 18.81 |
| All NULL | 24.64 | 20.04 | 1.78 | 1.52 |

CPU 44 confirmed the sparse result at 42.56 versus 25.30 ns for a
dynamic mask with set-bit traversal. Dense timings there were noisy
and also showed no dynamic-mask gain. A fixed shape needs a proof
that the same fields are present on every row. The probe supports
testing a sparse materialized operator next. It does not establish a
universal row format, SQL throughput or cross-process pointer validity.

Repeated 15-pair checks against 8eb7775 at size 1,024 on CPUs 2 and
44 showed elapsed changes of +2.44% and +3.45% cold, +2.90% and
+4.70% warm, −1.60% and −2.74% for ordered first and −6.17% and
−5.22% for UPDATE. Faster mixed throughput does not imply faster wide
results. See I15 and I16 for the older controls.

## Local shared memory handoff experiment, 2026-12-27

M39ab5a measured the transport separately, between two Linux processes.
The producer on CPU 2 alternated the two verified reply files, truncated
or repeated to the indicated byte count. The receiver ran on CPU 3
(shared last-level cache) or CPU 44 (separate cache, same NUMA node).
The isolated Python socketpair probe used sendmsg with an eight-byte
header and one contiguous body, receiving into a reused bytearray.
The per-reply alternative copied into a new memfd, unmapped the writer,
sealed against writes and resizing, sent one descriptor, checked and
mapped it read-only, then closed it. The reusable alternative sent one
descriptor at setup and copied each completed result into the same
single slot. The next request acknowledged the last read. The receiver
computed CRC32 over every byte in every arm and checked exact contents
in the warmup. No query execution or printing was timed.

Median microseconds per round trip across 11 alternating rounds, 12–350
requests per round. Setup is a separate one-time sample for the reusable
mapping, measured from receiver readiness through descriptor validation
and mapping. The sender could already be starting setup by that point.

| Client CPU | Bytes | Stream | Sealed per reply | Reused | Reusable setup |
|---:|---:|---:|---:|---:|---:|
| 3 | 64 | 18.0 | 60.02 | 16.01 | 483.1 |
| 3 | 4096 | 20.54 | 60.98 | 16.91 | 272.3 |
| 3 | 16384 | 24.51 | 77.03 | 20.13 | 270.0 |
| 3 | 65536 | 41.14 | 135.49 | 31.69 | 305.7 |
| 3 | 186687 | 76.46 | 268.88 | 58.27 | 382.6 |
| 3 | 524288 | 213.72 | 735.74 | 143.94 | 595.2 |
| 3 | 1493496 | 626.74 | 2014.67 | 369.45 | 1524.5 |
| 3 | 4194304 | 1580.15 | 5191.23 | 1093.09 | 3874.6 |
| 44 | 64 | 21.19 | 64.68 | 19.0 | 344.8 |
| 44 | 4096 | 24.36 | 66.82 | 20.38 | 302.0 |
| 44 | 16384 | 29.83 | 84.02 | 24.91 | 323.6 |
| 44 | 65536 | 50.73 | 150.71 | 41.73 | 347.6 |
| 44 | 186687 | 92.44 | 308.34 | 81.97 | 441.4 |
| 44 | 524288 | 222.68 | 748.62 | 195.26 | 689.2 |
| 44 | 1493496 | 632.51 | 1979.16 | 518.05 | 1442.8 |
| 44 | 4194304 | 1870.09 | 5631.72 | 1459.22 | 3436.9 |

For the 186,687-byte fixture, a warm mapping cut latency by 23.8% on
CPU 3 and 11.3% on CPU 44. The observed setup divided by per-call savings
was about 21 and 42 calls respectively. Per-reply sealing lost at every
size. This is a transport feasibility check. The Python call overhead,
single contiguous block, implicit acknowledgement and absence of stdout
limit extrapolation to the Rust server. Retest its actual client path.

The [Linux seal rules](https://man7.org/linux/man-pages/man2/F_ADD_SEALS.2const.html)
let an existing writable mapping survive F_SEAL_FUTURE_WRITE. An
interactive write from the producer was visible to the recipient before
any notification. A reusable slot must receive only finalized replies
authorized for that session, after the transaction service returns.
Sharing table pages, the worker pool or speculative query output would
expose unrelated or discarded data. Client write, resize and writable
mapping attempts failed. The receiver rejected missing, extra, unsealed
and wrong-length descriptors without a descriptor leak. Killing either
process before or after transfer demonstrated EOF and the continuing
validity of mappings already received. A descriptor alone never proves
a transaction committed.

## Native shared reply service, 2026-12-27

M39ab5b uses the release HA server with a 2 MiB slot per participating
connection and an explicit acknowledgement for each mapped reply.
These are local client latency measurements, separate from the prepared
warehouse comparison. The server on CPU 2 executed
`select v from m where id<N` over 256 resident rows with distinct
integer keys starting at zero and a 6,000-byte Korean string per row.
The client ran on CPU 3 or 44. Every query used the live SQL protocol,
including parsing, execution, formatting and delivery. There is no C
comparison in this test.

Across 15 alternating pairs per cell, the table gives median microseconds
per request for the ordinary stream and negotiated mapping, then the
median within-pair change in elapsed time. Negative is faster. The
6,020-byte control always travels inline.

| Bytes | Client CPU | Repeats | Direct stream / shared | File stream / shared | Pipe stream / shared |
|---:|---:|---:|---:|---:|---:|
| 6,020 | 3 | 256 | 28.65 / 28.50 (+0.15%) | 44.09 / 45.78 (+5.40%) | 35.60 / 38.33 (+7.97%) |
| 6,020 | 44 | 256 | 32.99 / 33.19 (+0.52%) | 48.01 / 50.82 (+5.91%) | 40.74 / 43.40 (+6.53%) |
| 96,036 | 3 | 128 | 66.46 / 52.37 (-20.82%) | 192.23 / 107.89 (-43.75%) | 67.36 / 98.70 (+46.56%) |
| 96,036 | 44 | 128 | 77.65 / 66.70 (-14.11%) | 182.26 / 117.63 (-35.52%) | 79.92 / 107.51 (+34.42%) |
| 384,084 | 3 | 48 | 195.63 / 140.01 (-27.59%) | 702.05 / 332.42 (-57.22%) | 199.87 / 335.13 (+69.49%) |
| 384,084 | 44 | 48 | 216.98 / 186.99 (-14.42%) | 623.28 / 319.40 (-48.54%) | 241.07 / 368.69 (+53.46%) |
| 1,536,277 | 3 | 24 | 1,923.80 / 1,766.09 (-5.67%) | 3,309.48 / 2,075.82 (-36.95%) | 1,961.29 / 2,554.43 (+29.96%) |
| 1,536,277 | 44 | 24 | 1,903.88 / 1,833.33 (-3.13%) | 3,414.67 / 2,221.20 (-34.58%) | 1,990.91 / 2,521.92 (+26.97%) |

- Direct uses two persistent connections to the real server. A Python
  client receives into a reusable buffer or reads the shared slot in
  place, computes CRC32 over the whole response and sends ACK only for
  mapped data. It also checks all bytes during warmup. Session setup
  is outside this interval.
- File and pipe use the Rust CLI, including process launch, handshake
  and shutdown amortized over the indicated repeats. Each file was
  opened before timing. Its size and CRC32 were checked after timing.
  The file result measures buffered writes without fsync. The pipe
  reader checksummed all bytes during the run. Before timing, both
  modes also matched the expected output byte for byte under strace.
- For two 384,084-byte replies, tracing showed the unmodified pipe path
  used 15 splice calls and two writes for trailing newlines. Mapped
  output instead issued four writes including newlines and two ACKs.
  For a regular file the ordinary path used 96 recvfrom calls and 188
  writes. The mapped path used two recvfrom calls for lengths, one
  recvmsg to obtain the descriptor and four writes. All four outputs
  matched at 768,170 bytes. Syscall counts can vary with short I/O.
- Prefer the stream when piping the CLI into another process. A client
  consuming data in place or repeatedly writing large results to a
  regular file can benefit from the mapping. The server still copies
  the authorized reply into the slot. A new client cannot recover that
  memory after failover. The server never treats ACK as COMMIT.

The ordinary and mapped four-worker durable batch tests matched every
reply and all nine recovered tables for both warehouse seeds. Separately
the independent-transaction test on the ordinary protocol reached
generation 402 with 400 commits and 200 reads at 1, 2 and 4 clients
on both seeds. It measured 44.79, 44.19 and 44.65 requests/s on A and
40.35, 29.73 and 31.52 on B. Four clients encountered 820 and 890
serialization conflicts respectively. Durable writer scaling remains
open. These rates are unrelated to volatile prepared SQL execution.

## Warehouse payment synchronization, 2026-12-27

M39ab3c keeps each district on its assigned C worker and sums the
warehouse increments in private signed 64-bit cents. Workers publish one
subtotal each at the existing payment barrier. Worker zero reduces them
during the timed interval. No subsequent fixture request reads this
column. This optimization depends on the fixture's dependency proof.
A general SQL transaction can observe intermediate values.

The old application made 100 mutex calls and 242–386 scheduler yields in
each of 14 instrumented runs. The retained code made zero mutex calls.
A separate candidate paused up to 32 times before yielding on a pending
order. It won just 69 of 180 pairs against the subtotal-only code, with
a loss on all four four-worker medians. It was dropped. The retained
subtotal change won 133 of 180 pairs against the original reference.

The table uses 15 alternating samples per worker count and placement.
The CPU column is the first CPU of a consecutive mask. Workers starting
at 44 share a last-level cache. Each C version used Clang 21, native
O3, full LTO and profile feedback. Both seeds reuse the frozen inputs.
Each run checks all reads and the final database. Timers include worker
creation, the barriers, arithmetic and join. SQL uses 4110426, with
preparation reported separately and complete replies checked after
execution. These are mixed resident requests/s. The two change columns
use medians of paired throughput changes, so they need not match the
ratios of independent medians.

| Seed | Workers | CPU | Prior indexed C | Retained indexed C | Paired C change | Extra pause vs retained | SQL prepare ms | SQL execute ms | Prepared SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 1,178,402 | 1,202,058 | +2.17% | -1.15% | 23.972 | 3.618 | 165,843 |
| A | 1 | 44 | 1,171,465 | 1,185,049 | +0.96% | -0.43% | 23.857 | 3.593 | 166,972 |
| A | 2 | 2 | 1,010,225 | 1,036,450 | +1.82% | +0.58% | 17.457 | 2.382 | 251,877 |
| A | 2 | 44 | 1,009,270 | 1,015,914 | +1.93% | +1.16% | 17.281 | 2.367 | 253,453 |
| A | 4 | 2 | 736,981 | 730,927 | +1.15% | -1.67% | 13.168 | 1.488 | 403,331 |
| A | 4 | 44 | 924,152 | 958,897 | +4.91% | -3.81% | 12.374 | 1.462 | 410,376 |
| B | 1 | 2 | 1,172,358 | 1,203,534 | +2.90% | -0.53% | 24.226 | 3.631 | 165,236 |
| B | 1 | 44 | 1,173,578 | 1,180,961 | +0.94% | -0.93% | 24.205 | 3.605 | 166,414 |
| B | 2 | 2 | 1,021,931 | 1,035,341 | +0.69% | -0.69% | 17.747 | 2.419 | 247,991 |
| B | 2 | 44 | 1,025,220 | 1,067,357 | +1.57% | -0.82% | 17.428 | 2.397 | 250,279 |
| B | 4 | 2 | 710,065 | 718,880 | +1.27% | -2.22% | 13.326 | 1.512 | 396,744 |
| B | 4 | 44 | 920,430 | 937,960 | +2.76% | -0.96% | 12.576 | 1.446 | 414,822 |

## Worker-local index lifetime, 2026-12-27

M39ab3a compares prepared SQL from 4110426 with the same release build
after the version check and group lifetime changes. Indexed and scan C
both use the retained 257a9c2 Clang build. All 720 fresh processes checked
the same two initial databases, 600 mixed requests each, the read results
and the nine final tables. SQL also checked every formatted reply.
CPU indicates the first logical CPU of a contiguous mask the width of the
worker count. Both placements are on the same physical NUMA node.

The unit is mixed requests/s on the adapted volatile workload. The
execution interval includes worker creation and join. SQL binding and
native code publication end before execution. SQL execution includes
lazy indexes, undo and text formatting. C validates the layout and
prepares its schedule and initial order directory before execution,
writes typed results and has no SQL transaction manager. Neither clock
measures replicated commits or official tpmC. The paired change is
the median of 15 per-pair changes, independent of the displayed marginal
medians. The last column divides indexed C by current prepared SQL.

| Seed | Workers | CPU | Previous SQL | Current SQL | Change | Wins | Prepare ms | Execute ms | Scan C | Indexed C | Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 166,228 | 170,062 | +2.07% | 13/15 | 24.099 | 3.528 | 222,559 | 1,175,153 | 6.91× |
| A | 1 | 44 | 166,480 | 170,273 | +2.37% | 14/15 | 24.063 | 3.524 | 223,314 | 1,194,489 | 7.02× |
| A | 2 | 2 | 251,519 | 256,989 | +2.07% | 13/15 | 17.421 | 2.335 | 313,911 | 1,040,691 | 4.05× |
| A | 2 | 44 | 253,560 | 257,282 | +0.93% | 13/15 | 17.252 | 2.332 | 312,634 | 1,039,643 | 4.04× |
| A | 4 | 2 | 404,918 | 400,169 | -0.67% | 6/15 | 13.081 | 1.499 | 285,766 | 716,314 | 1.79× |
| A | 4 | 44 | 406,286 | 413,381 | +1.67% | 10/15 | 12.368 | 1.451 | 339,404 | 960,829 | 2.32× |
| B | 1 | 2 | 163,960 | 170,167 | +3.74% | 15/15 | 24.171 | 3.526 | 228,953 | 1,169,142 | 6.87× |
| B | 1 | 44 | 165,852 | 171,665 | +3.35% | 15/15 | 24.047 | 3.495 | 227,079 | 1,185,457 | 6.91× |
| B | 2 | 2 | 249,004 | 257,800 | +3.82% | 14/15 | 17.513 | 2.327 | 310,204 | 1,044,630 | 4.05× |
| B | 2 | 44 | 245,002 | 256,782 | +4.55% | 14/15 | 17.283 | 2.337 | 348,553 | 1,022,268 | 3.98× |
| B | 4 | 2 | 401,570 | 408,055 | +2.45% | 9/15 | 13.148 | 1.470 | 284,005 | 717,618 | 1.76× |
| B | 4 | 44 | 412,817 | 412,923 | -0.36% | 6/15 | 12.403 | 1.453 | 346,696 | 968,487 | 2.35× |

The new build won 142 of 180 pairs. The rotation did not balance the
relative order of the two SQL binaries. In particular two of the four
four-worker medians fell. A separate SQL-only repeat below balances both
orders at every combination of seed, CPU set and worker count.

### Index and row diagnostics

In a separate one-worker diagnostic, instrumenting version creation
and expiry checks over five repetitions per seed gave the following
counts. Checks include cleanup in detach. Creations include refresh
after mutation. The candidate count sums returned slices and does
not measure scanned rows or early exits.

| Seed | Statements | Candidates | Index builds | Warm hits | Weak creations before / after | Strong checks before / after |
|---|---:|---:|---:|---:|---:|---:|
| A | 4,851 | 26,191 | 8 | 3,843 | 5,451 / 1,608 | 17,748 / 794 |
| B | 4,852 | 26,178 | 8 | 3,844 | 5,452 / 1,608 | 17,755 / 794 |

The remaining 1,600 refreshes occur after writes. STOCK alone accounted
for 1,000. For ORDER_LINE the first grid read 11,000 key pairs in 314
and 315 µs and built the layout in 91 and 87 µs. Each trace had 2,200
consecutive runs and 2,200 distinct pairs. The measurements are from an
instrumented build. Hardware cache counters were unavailable.

The A allocation probe recorded 1,854 allocations and 48 growths for
one worker, 1,883 and 48 for four. The one-worker trace issued 24
munmap calls. Four workers issued 107 system calls including startup,
futex waits and teardown. Neither published executable pages during
execution. Neither change eliminates the cost of destroying single-use
bindings. The one-worker trace still freed 29,280 allocations.

Compared with b1c292d over 15 CPU 2 pairs at 1,024 rows, ordered first
row time changed by +0.03%, cold and reused projection by −9.41% and
−10.12%, and full-table update by +1.95%. The latter was slower in 13
pairs. The control cases use different historical baselines for I15
and I16. Neither issue is closed by this run.

### Balanced SQL-only repeat

Fifteen runs in each relative order per row gave 360 additional pairs.
Pooling paired percentage changes by worker count gave +3.21% at one
worker (117 wins in 120), +2.65% at two (115 in 120) and +0.15% at
four (61 in 120). At four workers both changes on CPUs 44–47 were
negative. Treat four-worker throughput as inconclusive. Keep the
bounded group lifetime and the one- and two-worker gains.

| Seed | Workers | CPU | Previous SQL | Current SQL | Paired change | Wins |
|---|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 165,791 | 169,793 | +2.15% | 29/30 |
| A | 1 | 44 | 166,674 | 171,169 | +2.37% | 30/30 |
| A | 2 | 2 | 251,684 | 256,319 | +2.05% | 27/30 |
| A | 2 | 44 | 253,565 | 258,594 | +1.91% | 29/30 |
| A | 4 | 2 | 403,321 | 406,591 | +0.60% | 17/30 |
| A | 4 | 44 | 412,331 | 412,030 | -0.90% | 11/30 |
| B | 1 | 2 | 164,348 | 170,452 | +3.61% | 29/30 |
| B | 1 | 44 | 165,355 | 172,056 | +4.09% | 29/30 |
| B | 2 | 2 | 244,604 | 256,750 | +4.02% | 30/30 |
| B | 2 | 44 | 249,348 | 257,008 | +3.08% | 29/30 |
| B | 4 | 2 | 399,198 | 407,790 | +2.21% | 18/30 |
| B | 4 | 44 | 409,079 | 410,682 | -0.14% | 15/30 |

A 30-pair balanced repeat on each CPU against the same b1c292d cost
probe reproduced a slowdown outside the prepared SELECT path. Formatting
a previously materialized 1,024-row single-column result took 20.41%
and 21.15% longer, about 11 µs instead of 9 µs. Neither formatter uses
the index. The prepared two-column projection took 11.31% and 11.37%
less time, while the prepared update took 1.68% and 1.46% longer. See
I16 and I17. These are separate operations with different inputs.

## Cold two-key index reads, 2026-12-27

M39ac1 follows the C comparison from the previous section. C addresses
a contiguous line array. SQL must verify each coordinate on the current
table, whose rows are separate allocations. The SQL index builder now
hints the primary cell eight rows ahead on x86-64. An incomplete future
row simply skips the hint. No SQL statement, candidate or key is skipped.

In an isolated build of 0fc54f4, one dispatch per grid chose a constant
lookahead distance. Zero was the unhinted control. The five other
variants each emitted a PREFETCHT0. Twelve rotations per workload,
placement and worker count reversed order halfway through. All 576
fresh-process replays checked every result. The table shows median µs
to read the 11,000 ORDER_LINE pairs and update the two bounds, including
scratch allocation. Directory construction and statement execution are
outside this diagnostic timer. The physical host reported one NUMA node.
CPUs 2–5 span two L3 domains. CPUs 44–47 share one. Cache event counters
were unavailable. These measurements do not establish a cache miss rate.

| Seed | Workers | First CPU | No hint | 4 ahead | 8 ahead | 16 ahead | 32 ahead | 64 ahead |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 294.3 | 180.8 | 145.6 | 158.7 | 162.9 | 167.6 |
| A | 1 | 44 | 300.6 | 185.1 | 146.5 | 165.4 | 165.5 | 187.9 |
| A | 4 | 2 | 306.1 | 189.8 | 150.9 | 167.4 | 172.7 | 174.5 |
| A | 4 | 44 | 319.6 | 199.2 | 159.9 | 178.5 | 181.4 | 184.6 |
| B | 1 | 2 | 286.5 | 178.4 | 142.2 | 160.6 | 168.9 | 171.6 |
| B | 1 | 44 | 284.0 | 179.5 | 143.2 | 160.8 | 165.9 | 171.7 |
| B | 4 | 2 | 301.6 | 184.7 | 151.2 | 168.1 | 172.4 | 176.4 |
| B | 4 | 44 | 315.9 | 202.0 | 162.6 | 182.2 | 188.5 | 209.6 |

Eight rows gave the lowest median gather time in every group. At
four workers this is only one part of the elapsed time. The binder
assigns 2,100 STOCK statements to one worker, 1,000 ITEM statements
to a second, 900 ORDERS, CUSTOMER and HISTORY statements to a third,
and 851 or 852 DISTRICT, ORDER_LINE and WAREHOUSE statements to a fourth.
The change can help that fourth worker without shortening the longest
worker's execution. The SQL scheduler retains same-table order for
snapshot and read-after-write correctness.

### Release execution

The release branch uses a fixed distance and no diagnostic clock or
environment switch. Disassembly of the optimized lookup shows the
row and column guards before one PREFETCHT0. Before the change the
same check found no such instruction. The previous binary is 0fc54f4.
The Clang 21.1.8 controls use the same optimized 257a9c2 reference,
including full LTO and profile feedback. Each measurement reloads the
same fixture, including the mutations from the five driver phases only
during execution. Checked all read results and nine final tables after
execution, plus all SQL replies. SQL preparation includes parsing,
binding and native publication. SQL execution includes the first index
build, worker lifetime, undo and formatted replies. C prepares its
initial order index and dependency schedule before the timed interval
and returns typed values. All rates are volatile mixed requests/s.
Changes use paired medians over 15 trials. The last column is the ratio
of the indexed C and current SQL throughput medians.

| Seed | Workers | CPU | Previous SQL | Current SQL | Change | Wins | Prepare ms | Execute ms | Scan C | Indexed C | Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 170,100 | 176,560 | +3.74% | 15/15 | 24.259 | 3.398 | 224,773 | 1,170,576 | 6.63× |
| A | 1 | 44 | 171,428 | 178,146 | +4.14% | 15/15 | 24.112 | 3.368 | 225,991 | 1,187,002 | 6.66× |
| A | 2 | 2 | 255,999 | 268,856 | +5.61% | 13/15 | 17.542 | 2.232 | 293,761 | 1,042,809 | 3.88× |
| A | 2 | 44 | 258,755 | 271,974 | +5.13% | 15/15 | 17.325 | 2.206 | 331,872 | 995,946 | 3.66× |
| A | 4 | 2 | 391,188 | 374,241 | +0.79% | 8/15 | 13.184 | 1.603 | 270,874 | 738,401 | 1.97× |
| A | 4 | 44 | 410,596 | 415,344 | +1.14% | 11/15 | 12.422 | 1.445 | 315,815 | 933,416 | 2.25× |
| B | 1 | 2 | 170,543 | 177,366 | +3.88% | 14/15 | 24.319 | 3.383 | 216,257 | 1,187,686 | 6.70× |
| B | 1 | 44 | 171,201 | 178,504 | +4.21% | 15/15 | 24.194 | 3.361 | 228,882 | 1,185,288 | 6.64× |
| B | 2 | 2 | 256,634 | 272,682 | +6.06% | 15/15 | 17.861 | 2.200 | 314,091 | 1,052,021 | 3.86× |
| B | 2 | 44 | 257,281 | 271,699 | +5.46% | 15/15 | 17.339 | 2.208 | 327,982 | 1,074,620 | 3.96× |
| B | 4 | 2 | 391,900 | 393,339 | +7.56% | 10/15 | 13.474 | 1.525 | 269,251 | 737,209 | 1.87× |
| B | 4 | 44 | 411,016 | 419,390 | +1.36% | 10/15 | 12.486 | 1.431 | 346,448 | 922,516 | 2.20× |

The build won 156 of 180 SQL pairs. On A at CPUs 2–5 the current
median was 374,241 versus 391,188 even though eight of the fifteen
pairs improved. The paired statistic and the change in the medians
answer different questions. Four-worker SQL exceeded scan C on all
four comparisons. Indexed C was still 1.87–2.25 times faster.

On A the allocation control was unchanged from 0fc54f4. One worker
allocated 1,854 times and grew 48 buffers. Four workers allocated 1,883
times and grew 48 buffers. Neither published code during execution. The
one-worker system trace showed 24 unmaps. Four workers issued 100
system calls including thread creation, synchronization and teardown.
In separate 30-pair 1,024-row controls, standalone formatting time
changed +1.21% and −0.26% on CPUs 2 and 44. Prepared first row time
changed +0.40% and +0.54%, reused projection +0.36% and +0.32%, and
full-table update +0.56% and +0.27%. These controls do not construct a
two-column grid. I15, I16 and I17 remain open.

### Balanced prefetch repeat

Repeating just the release SQL pair fifteen times in each order gave
median paired throughput changes of +4.09%, +5.18% and +0.95% at
one, two and four workers. These are 120 pairs per worker count.
One worker won all 120 pairs, two won 118, and four won 77. At four
workers the improvement is modest and placement sensitive.

| Seed | Workers | CPU | Previous SQL | Current SQL | Paired change | Wins |
|---|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 167,971 | 174,647 | +4.07% | 30/30 |
| A | 1 | 44 | 172,043 | 178,643 | +4.11% | 30/30 |
| A | 2 | 2 | 259,518 | 273,428 | +5.33% | 30/30 |
| A | 2 | 44 | 261,241 | 272,847 | +4.47% | 28/30 |
| A | 4 | 2 | 403,631 | 405,212 | +0.82% | 17/30 |
| A | 4 | 44 | 413,477 | 419,089 | +0.99% | 23/30 |
| B | 1 | 2 | 170,703 | 178,038 | +4.31% | 30/30 |
| B | 1 | 44 | 172,121 | 179,018 | +4.05% | 30/30 |
| B | 2 | 2 | 259,433 | 274,234 | +5.36% | 30/30 |
| B | 2 | 44 | 258,649 | 273,206 | +5.37% | 30/30 |
| B | 4 | 2 | 403,105 | 408,209 | +0.25% | 16/30 |
| B | 4 | 44 | 413,840 | 416,437 | +1.28% | 21/30 |

### Warm rows, new index per execution

A separate single-worker control retained the same number of initial
orders from each of the ten districts on A. The query counted rows with
ol_o_id=1 and ol_d_id=1. Every reply returned five. Each batch was
prepared before its timer and built its own index. The table data and
reply capacity stayed warm. Each process discarded one warmup, then
reported the upper middle of 64 times. Twelve alternating pairs per CPU
gave the following paired changes in elapsed time. Negative is faster.

| Rows | CPU 2 | CPU 44 |
|---:|---:|---:|
| 100 | +0.11% | −0.51% |
| 500 | −1.29% | −2.99% |
| 1,000 | −3.84% | −4.31% |
| 5,000 | −7.38% | −7.11% |
| 10,000 | −7.82% | −7.30% |

Keep the checked hint. This is evidence for the tested CPU, allocation
pattern and two-column workload. The processor may ignore the hint.

The independent durable control recovered all nine tables at generation
402 for each seed and each of one, two and four clients. Every run
verified 400 commits and 200 reads. With four clients the two runs saw
818 and 802 definite serialization conflicts, including retries, and
completed 44.14 and 30.14 mixed requests/s respectively. These single
observations include publication and client interaction. Do not compare
them with the volatile C benchmark.

## Private arguments for shared native expressions, 2026-12-27

M39ac2a compares against the 20c2ace release. The C new-order
operation reuses fixed arithmetic and supplies the quantity from its
request. The previous SQL implementation shared machine code but
copied each numeric frame, column-slot vector and typed literal vector
for every site. Destroying them counted against execution because the
prepared batch is single-use. The new binding shares both native
programs and the resolved column slots for the same expression shape
within a table. Each site owns its arguments and scratch. Two literals
and four numeric slots cover a point predicate with two distinct input
columns. Larger expressions use private dynamic buffers.

### Worker diagnostic

Measured separate diagnostic binaries on CPUs 2–5, nine fresh processes
per mode and seed. The worker clock surrounds the native program.
CPU time comes from CLOCK_THREAD_CPUTIME_ID. It excludes launching
workers and combining output. The workload is unchanged. Each process
checks all reads, replies and the nine final tables. The detailed
instrumentation adds timing calls around phases and drops the update
bindings explicitly after their last use. It increases elapsed time, so
compare the same phase across builds. All headline comparisons below
use uninstrumented release binaries.

Median worker elapsed time in µs, with each seed shown separately.

| Worker | Statements | A previous | A current | B previous | B current |
|---|---:|---:|---:|---:|---:|
| STOCK | 2,100 | 1,292 | 991 | 1,271 | 995 |
| ITEM | 1,000 | 563 | 495 | 566 | 513 |
| ORDERS, CUSTOMER, HISTORY | 900 | 1,044 | 990 | 1,047 | 1,003 |
| DISTRICT, ORDER_LINE, WAREHOUSE | 851 or 852 | 1,016 | 1,009 | 1,024 | 1,072 |

STOCK worker CPU time fell from 1,287 to 992 µs on A and 1,265 to
997 µs on B. In the detailed run, dropping predicates and assignments
for its 1,000 updates took 344 → 146 µs on A and 349 → 155 µs on B.
The native mutation loop including staging and NOT NULL checks took
240 → 212 and 244 → 209 µs. Lookup alone still took about 32 µs.
The read phase including cleanup and output fell from 428 to 357 and
421 to 332 µs. PreparedExpr, Update and Plan stayed at 200, 280 and
456 bytes on this build. The slowest median moved to the group with
ORDER_LINE. Its update and staging phase rose from 252 to 272 and
251 to 273 µs, so isolate that work before changing scheduling.

### Prepared execution against Clang C

Replayed the two frozen traces from the preceding experiment. Each
contains 600 mixed requests, equivalent to 4,851 or 4,852 SQL statements.
Each of 720 fresh processes checked the reads and the nine final tables.
For each seed, worker count and starting CPU, rotate four executables
over 15 rounds. The four-worker mask starting at CPU 2 spans two L3
domains. CPUs 44–47 share one. Both are on the same physical NUMA node.

Throughput is median mixed requests/s. Changes and wins pair the new
SQL execution with 20c2ace within each round. Both SQL engines parse,
bind and compile before the measured execution. The two time columns
show current preparation and execution separately. Execution includes
worker startup, lazy index work, undo, binding destruction and formatted
replies. The unchanged 257a9c2 Clang 21.1.8 C controls use native
optimization, -O3, LTO and profile feedback. Indexed C prepares its
initial order index and schedule before execution and returns typed
results without SQL formatting or undo. Ratio divides indexed C by SQL.
These are volatile, single-use prepared programs. Neither clock measures
replication or durable commits. The workload is derived from TPC-C and
does not produce a reportable tpmC score.

| Seed | Workers | CPU | Previous SQL | Current SQL | Change | Wins | Prepare ms | Execute ms | Scan C | Indexed C | Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 176,373 | 205,967 | +16.31% | 15/15 | 23.256 | 2.913 | 223,961 | 1,185,848 | 5.76× |
| A | 1 | 44 | 176,950 | 207,195 | +16.70% | 15/15 | 22.994 | 2.896 | 224,896 | 1,190,989 | 5.75× |
| A | 2 | 2 | 271,176 | 293,265 | +7.74% | 14/15 | 16.832 | 2.046 | 306,356 | 990,009 | 3.38× |
| A | 2 | 44 | 272,029 | 294,450 | +8.16% | 14/15 | 16.619 | 2.038 | 319,824 | 1,017,580 | 3.46× |
| A | 4 | 2 | 403,126 | 486,860 | +21.47% | 13/15 | 12.733 | 1.232 | 258,703 | 708,896 | 1.46× |
| A | 4 | 44 | 412,725 | 499,422 | +20.88% | 15/15 | 11.766 | 1.201 | 340,528 | 958,479 | 1.92× |
| B | 1 | 2 | 175,597 | 205,489 | +16.97% | 15/15 | 23.256 | 2.920 | 229,461 | 1,171,511 | 5.70× |
| B | 1 | 44 | 178,419 | 207,755 | +16.44% | 15/15 | 23.039 | 2.888 | 230,224 | 1,191,438 | 5.73× |
| B | 2 | 2 | 270,284 | 293,870 | +8.10% | 14/15 | 16.941 | 2.042 | 329,018 | 1,053,339 | 3.58× |
| B | 2 | 44 | 271,150 | 295,360 | +8.70% | 15/15 | 16.606 | 2.031 | 331,952 | 1,000,510 | 3.39× |
| B | 4 | 2 | 406,378 | 491,514 | +20.72% | 15/15 | 12.515 | 1.221 | 267,711 | 724,268 | 1.47× |
| B | 4 | 44 | 412,153 | 508,128 | +24.01% | 15/15 | 11.738 | 1.181 | 342,085 | 939,914 | 1.85× |

SQL improved in 175 of 180 pairs. The median paired gain was 16.11%.
At four workers it exceeded scan C on both placements. Indexed C
remained 1.46–1.92× faster at four workers and 5.70–5.76× faster at
one. Comparing the fastest four-worker SQL case with one-worker C
also shows why these timings should include a scaling check. Indexed
C achieved its highest throughput at one worker. The smaller execution
time makes startup and synchronization relatively more expensive.

### Balanced repeat

For a separate SQL-only control, alternate which release starts first,
15 times each way per configuration. Each of the 720 runs uses a fresh
process. Throughput and paired changes use the same definitions.

| Seed | Workers | CPU | Previous SQL | Current SQL | Paired change | Wins |
|---|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 176,524 | 205,914 | +16.53% | 30/30 |
| A | 1 | 44 | 177,589 | 207,247 | +17.13% | 30/30 |
| A | 2 | 2 | 270,507 | 291,731 | +7.99% | 30/30 |
| A | 2 | 44 | 272,155 | 294,804 | +8.44% | 30/30 |
| A | 4 | 2 | 405,473 | 499,460 | +24.00% | 30/30 |
| A | 4 | 44 | 413,684 | 501,280 | +20.94% | 30/30 |
| B | 1 | 2 | 176,712 | 206,202 | +16.64% | 30/30 |
| B | 1 | 44 | 177,312 | 207,758 | +16.86% | 30/30 |
| B | 2 | 2 | 270,300 | 293,212 | +8.48% | 30/30 |
| B | 2 | 44 | 270,372 | 292,964 | +8.33% | 30/30 |
| B | 4 | 2 | 402,030 | 492,403 | +21.56% | 29/30 |
| B | 4 | 44 | 413,493 | 505,191 | +22.55% | 30/30 |

Across both seeds and placements, the paired gains were 16.80% at
one worker, 8.29% at two and 21.99% at four, with 120, 120 and 119 wins
in 120 pairs each.

### Allocation and row controls

In the separately metered A replay, one-worker preparation made 9,382
allocations, down from 32,636. Four workers made 9,416, down from
32,670. Binding requested 594,632 fewer bytes in each configuration.
Execution frees fell from 29,280 to 6,068 and 29,315 to 6,103. New
allocations stayed at 1,854 and 1,883. At one worker the only traced
execution calls were 24 munmap operations. Four workers made 96 calls
including thread startup and teardown. Neither published code during
execution. The 64, 256 and 1,024 statement mixed replies freed
124, 316 and 1,084 objects, down from 404, 1,460 and 5,684.

These changes also affect single statements that visit many rows.
The following independent 30-pair controls report median ns per operation
at 1,024 rows and paired elapsed change. Positive means slower here.

| Operation | CPU 2 previous → current | Change | CPU 44 previous → current | Change |
|---|---:|---:|---:|---:|
| Standalone format | 10,452 → 8,938 | −14.42% | 11,201 → 8,997 | −18.01% |
| Ordered first row | 33,113 → 33,778 | +2.27% | 33,087 → 34,053 | +2.58% |
| Cold projection | 50,491 → 55,992 | +13.04% | 51,287 → 58,363 | +13.27% |
| Warm projection | 48,280 → 54,199 | +12.01% | 49,679 → 54,409 | +10.90% |
| Full update | 53,516 → 54,507 | +1.99% | 53,864 → 54,628 | +1.71% |

Both projections slowed in all 30 pairs on both CPUs. Both releases
made the same two munmap calls per phase. Warm projection requested
977 bytes in nine allocations. Cold projection requested 1,526,771
bytes in twelve allocations and five growths. Both freed 23 objects
instead of 69. Investigate the per-row numeric call separately from
the per-statement savings. See I15–I17 in the issue log.

### Independent durable transactions

Each configuration ran 400 write transactions and 200 reads, checked all
replies, killed the primary with a further uncommitted write and verified
all nine tables after promotion and cold restart at generation
402. The following rates include the transaction work, synchronous
publication and serialization retries. Each entry is one run. The
concurrent clients write to the same warehouse.

| Seed | Clients | Requests/s | Serialization conflicts | p99 ms |
|---|---:|---:|---:|---:|
| A | 1 | 44.54 | 0 | 49.5 |
| A | 2 | 43.87 | 270 | 225.9 |
| A | 4 | 44.45 | 759 | 411.1 |
| B | 1 | 34.29 | 0 | 75.0 |
| B | 2 | 31.50 | 313 | 312.7 |
| B | 4 | 30.60 | 860 | 898.2 |

The volatile prepared speedup does not resolve durable writer contention.
More concurrent writers produced additional retries and long tails.

## Inline numeric dispatch and local client verification, 2026-12-27

A scan of 1,024 matching rows across sixteen two-column statements
evaluates the predicate 16,384 times. In the 246af59 release,
PreparedExpr::with_inputs passed two arguments on the stack at each
numeric call. Both its local and shared branches called the same
out-of-line helper. Grouping immutable metadata into a single object
reduced argument count but gave mixed results in a scratch build.
Forcing the checked numeric helper inline improved the four prepared
phases on both CPUs versus an otherwise identical scratch control.
This experiment rotated the three scratch variants and two actual
releases over 200 fresh processes. Their absolute timings differed, so
the acceptance test uses the release binaries separately.

The release caller now invokes the generated numeric entry directly.
The frame-length check, typed native exits and private argument storage
are unchanged. At one and four workers trace A still allocated 9,382
and 9,416 objects at bind and freed 6,068 and 6,103 in execution.
The execution traces contained 24 and 97 system calls and no executable
publications. Warm projection used 977 bytes in nine allocations with
no growth.

### Full scans

Each comparison used 30 alternating pairs per CPU and reference version.
The first two columns of changes compare elapsed time with 246af59.
The other two use the older 20c2ace build to check for recovery of the
regression from the preceding section. Negative is faster. All values
are paired medians at 1,024 rows.

| Operation | CPU 2 vs 246af59 | CPU 44 vs 246af59 | CPU 2 vs 20c2ace | CPU 44 vs 20c2ace |
|---|---:|---:|---:|---:|
| Standalone format | +0.58% | +7.24% | −13.85% | −13.65% |
| Ordered first row | −12.30% | −12.43% | −9.97% | −10.38% |
| Cold projection | −14.65% | −13.13% | −2.34% | −2.23% |
| Reused projection | −15.83% | −16.09% | −5.44% | −6.95% |
| Full update | −18.49% | −17.82% | −16.23% | −15.81% |

Each prepared phase won every pair versus 246af59. Against 20c2ace,
cold projection won 22 and 24 of 30 pairs. Reused projection won
29 on each CPU. Ordered reads and updates won all pairs. The standalone
format phase receives materialized rows and does not invoke the numeric
JIT. Its change against 246af59 remains unexplained. See I17.

### Matched execution

Use the two frozen seeds, the same worker placements and the unchanged
Clang C executables and timing boundaries from the preceding section.
Compare the inlined release with 246af59. The table shows medians in
mixed requests/s, paired changes, wins and the separate SQL preparation
and execution times. Ratio is indexed C throughput divided by SQL.

| Seed | Workers | CPU | Previous SQL | Current SQL | Change | Wins | Prepare ms | Execute ms | Scan C | Indexed C | Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 201,799 | 204,310 | +2.04% | 12/15 | 23.494 | 2.937 | 220,110 | 1,144,488 | 5.60× |
| A | 1 | 44 | 205,658 | 207,827 | +0.96% | 11/15 | 23.076 | 2.887 | 226,886 | 1,181,054 | 5.68× |
| A | 2 | 2 | 291,461 | 295,179 | +1.48% | 11/15 | 16.973 | 2.033 | 306,096 | 1,003,103 | 3.40× |
| A | 2 | 44 | 292,766 | 297,552 | +1.28% | 15/15 | 16.419 | 2.016 | 289,850 | 1,033,914 | 3.47× |
| A | 4 | 2 | 461,231 | 474,441 | +1.22% | 11/15 | 12.903 | 1.265 | 270,586 | 717,111 | 1.51× |
| A | 4 | 44 | 502,372 | 514,793 | +2.78% | 13/15 | 11.793 | 1.166 | 308,080 | 948,723 | 1.84× |
| B | 1 | 2 | 203,048 | 206,781 | +1.82% | 11/15 | 23.615 | 2.902 | 215,678 | 1,153,638 | 5.58× |
| B | 1 | 44 | 206,903 | 208,289 | +0.28% | 12/15 | 23.069 | 2.881 | 221,892 | 1,193,600 | 5.73× |
| B | 2 | 2 | 293,590 | 296,403 | +1.09% | 11/15 | 16.931 | 2.024 | 301,078 | 1,003,103 | 3.38× |
| B | 2 | 44 | 294,791 | 297,894 | +0.98% | 11/15 | 16.640 | 2.014 | 327,984 | 1,041,699 | 3.50× |
| B | 4 | 2 | 488,995 | 489,940 | +1.39% | 8/15 | 12.476 | 1.225 | 277,150 | 717,086 | 1.46× |
| B | 4 | 44 | 510,366 | 517,448 | +1.75% | 12/15 | 11.735 | 1.160 | 336,642 | 940,187 | 1.82× |

The new build won 138 of 180 pairs with a 1.25% median paired gain.
The four-worker rates span 474,441–517,448 for SQL and 717,086–948,723
for indexed C. The C advantage is 1.46–1.84× within each matching cell.
These numbers exclude parsing, binding and compilation for SQL. They
also exclude durable publication. The typed C reference has less work
per request. It leaves out SQL reply formatting and undo.

### Direct shared-memory client

This retest uses the release HA binary and the persistent direct client
from the [shared reply experiment](#native-shared-reply-service-2026-12-27).
The client allocates a reusable receive buffer only for socket payloads.
For a mapped reply it reads the eight-byte header, validates the size,
checksums a view of the read-only mapping, releases that view and sends
the acknowledgement. It allocates no private payload buffer. The server
still copies the completed reply into one connection-private 2 MiB slot.
This copy keeps speculative worker data out of the client mapping.

The numbers include the actual SQL query and consumption of all bytes.
Each pair alternates the two connections. The server uses CPU 2.
Times are median µs per request. Negative paired change is faster.

| Bytes | Client CPU | Repeats | Stream µs | Negotiated µs | Paired change | Negotiated wins |
|---:|---:|---:|---:|---:|---:|---:|
| 6,020 | 3 | 256 | 28.47 | 28.55 | +0.25% | 5/15 |
| 6,020 | 44 | 256 | 33.49 | 33.70 | −0.22% | 8/15 |
| 96,036 | 3 | 128 | 65.47 | 52.51 | −19.80% | 15/15 |
| 96,036 | 44 | 128 | 76.53 | 66.36 | −13.21% | 15/15 |
| 384,084 | 3 | 48 | 194.05 | 139.71 | −28.01% | 15/15 |
| 384,084 | 44 | 48 | 214.32 | 183.82 | −14.29% | 15/15 |
| 1,536,277 | 3 | 24 | 1,839.18 | 1,688.61 | −8.38% | 15/15 |
| 1,536,277 | 44 | 24 | 1,865.80 | 1,805.36 | −3.21% | 15/15 |

All 90 eligible pairs favored the mapping. Both connections carried the
6,020-byte control inline. This direct client consumes data in place.
For CLI output through pipes the earlier splice comparison still applies.

### Balanced SQL repeat

The two releases take turns launching first. There are 30 pairs per
configuration and 720 fresh processes.

| Seed | Workers | CPU | Previous SQL | Current SQL | Paired change | Wins |
|---|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 205,316 | 208,185 | +1.43% | 27/30 |
| A | 1 | 44 | 208,106 | 210,427 | +1.25% | 26/30 |
| A | 2 | 2 | 293,152 | 299,421 | +1.85% | 24/30 |
| A | 2 | 44 | 294,703 | 300,211 | +1.98% | 28/30 |
| A | 4 | 2 | 479,882 | 499,998 | +3.27% | 19/30 |
| A | 4 | 44 | 508,744 | 512,448 | +1.37% | 21/30 |
| B | 1 | 2 | 207,272 | 207,849 | +0.59% | 22/30 |
| B | 1 | 44 | 207,660 | 208,845 | +0.49% | 22/30 |
| B | 2 | 2 | 295,522 | 299,575 | +0.85% | 21/30 |
| B | 2 | 44 | 296,681 | 301,084 | +1.10% | 25/30 |
| B | 4 | 2 | 398,103 | 363,076 | -0.09% | 15/30 |
| B | 4 | 44 | 502,462 | 516,613 | +3.02% | 22/30 |

Pooling the 120 pairs per worker count gives +0.98%, +1.51% and +1.87%
with 97, 98 and 77 wins. Seed B on CPUs 2–5 was inconclusive at four
workers. It split 15–15 and lost 0.09% in paired throughput. Its
separate medians were 398,103 and 363,076. The middle half of runs
ranged from 298,254 to 463,095 before and 233,634 to 477,236 after.
The comparable current range on CPUs 44–47 was 501,041 to 520,527.
Timing varied in preparation as well. These measurements do not
establish why the spread increased. No trials were removed.

### Independent durable retest

Each configuration ran 400 write transactions and 200 reads, checked all
replies, killed the primary with a further uncommitted write and verified
all nine tables after promotion and cold restart at generation
402. The following rates include the transaction work, synchronous
publication and serialization retries. Each entry is one run. The
concurrent clients write to the same warehouse.

| Seed | Clients | Requests/s | Serialization conflicts | p99 ms |
|---|---:|---:|---:|---:|
| A | 1 | 45.73 | 0 | 44.7 |
| A | 2 | 43.50 | 315 | 261.8 |
| A | 4 | 42.83 | 771 | 550.3 |
| B | 1 | 44.16 | 0 | 45.7 |
| B | 2 | 37.13 | 309 | 345.5 |
| B | 4 | 30.87 | 845 | 615.9 |

The volatile prepared speedup does not resolve durable writer contention.
More concurrent writers produced additional retries and long tails.

### Original row controls

The original 401cbff and 728d127 runners use the same source and
require independently owned strings. Rebuilt that exact runner against
the current release library. Compare b1c292d to the current runner
using borrowed results. The standalone format fixture is identical
in those two versions and takes materialized rows. Rotate the five
executables over thirty rounds in both directions per CPU, check the
actual outputs and compare each old binary with the current binary
using the same API. Times are median ns per operation at 1,024 rows.
Change is the median paired elapsed change. Negative is faster.

| CPU | Operation | Baseline | Runner | Previous ns | Current ns | Change | Wins |
|---:|---|---|---|---:|---:|---:|---:|
| 2 | prepared_first | 401cbff | owned | 31,995 | 29,631 | -7.28% | 30/30 |
| 2 | prepared_project | 728d127 | owned | 52,673 | 47,115 | -10.44% | 29/30 |
| 2 | prepared_update | 728d127 | owned | 53,337 | 57,407 | +7.68% | 0/30 |
| 2 | prepared_project | b1c292d | borrowed | 56,598 | 48,970 | -11.92% | 24/30 |
| 2 | prepared_reuse | b1c292d | borrowed | 55,498 | 45,539 | -16.72% | 29/30 |
| 2 | format | b1c292d | borrowed | 8,940 | 9,437 | +4.72% | 7/30 |
| 44 | prepared_first | 401cbff | owned | 31,999 | 29,769 | -7.58% | 30/30 |
| 44 | prepared_project | 728d127 | owned | 52,965 | 47,063 | -11.13% | 30/30 |
| 44 | prepared_update | 728d127 | owned | 53,495 | 57,596 | +7.74% | 0/30 |
| 44 | prepared_project | b1c292d | borrowed | 54,754 | 49,729 | -8.86% | 23/30 |
| 44 | prepared_reuse | b1c292d | borrowed | 52,913 | 46,078 | -8.59% | 30/30 |
| 44 | format | b1c292d | borrowed | 8,822 | 9,265 | +3.97% | 7/30 |

I15 recovered in all 60 pairs. The projection part of I16 also
recovered, including the owned API. The owned full update lost every
pair against 728d127, even though the borrowed update improved against
both recent releases. Rebuilding the caller changes both the output
ownership and the executable layout. Isolate those before attributing
the difference. I17 remains slower on both CPUs against b1c292d.

## Autocommit writer admission, 2026-12-27

The resident service publishes a single committed generation. Under
contention, writers formerly made private copies and computed complete
replies against a generation that another writer would replace. On
trace A, four clients encountered 314 conflicts in NewOrder, 232 in
Payment and 225 in Delivery. The two read phases had none. Each conflict
forced a new request from the client. No file sync could make a stale
snapshot eligible to commit.

A writing batch now parses before admission, gives up its extra parsing
threads, waits in FIFO order and takes a new snapshot after admission.
It must reserve the requested workers again before execution. Standalone
autocommit INSERT, UPDATE, DELETE and MERGE statements also acquire
a turn before selecting a snapshot. Explicit transactions continue
on their original snapshot and can still conflict at commit. The
single publisher and two-copy file protocol are unchanged.

### Contention and recovery probes

- A disposable server held the publication lock while six clients issued
  ten requests each. Half updated one table and half updated two in a
  batch. With the previous binary the workload returned 42 serialization
  errors without retries. The new binary completed all 60 requests and
  returned totals of 60 and 30. A stale explicit writer still received
  ORA-08177. The automated test additionally rejects a duplicate key
  after an update, commits one more write and checks 61 and 30 after a
  cold restart at generation 66.
- With one extra worker allowed, a concurrent two-worker SELECT returned
  the original values while one writer was waiting on the publication
  lock and a second on admission. Killing the primary then closed both
  connections without a reply. The standby served generation 5, preserved
  both original values and published a new transaction at generation 6.
- A client left a 72,518-byte mapped reply unacknowledged at generation
  4. A second connection published generation 5. The original connection
  acknowledged its reply and saw all three rows. All three live probes
  passed in debug and release.

### Durable client results

The same frozen input files and driver schedules were used as in the
[prior durable test](#independent-durable-retest). Every configuration
executes 400 separate writes and 200 reads. Timing includes admission,
commits and any serialization retries. The test checks replies against
the serial oracle, starts one additional uncommitted update, kills the
primary and verifies all nine tables at generation 402 on the promoted
standby and again on cold restart. It now also fails if any request
needed a serialization retry. Each cell is one run. Storage latency
varies between runs, so use the conflict counts as the direct measure
of avoided work. These are derived requests per second, outside any
audited TPC-C measurement.

| Seed | Clients | Before req/s | Now req/s | Before conflicts | Now conflicts | Before p99 ms | Now p99 ms |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 45.73 | 45.01 | 0 | 0 | 44.7 | 43.7 |
| A | 2 | 43.50 | 44.47 | 315 | 0 | 261.8 | 83.2 |
| A | 4 | 42.83 | 44.20 | 771 | 0 | 550.3 | 157.9 |
| B | 1 | 44.16 | 44.17 | 0 | 0 | 45.7 | 48.7 |
| B | 2 | 37.13 | 35.22 | 309 | 0 | 345.5 | 132.6 |
| B | 4 | 30.87 | 29.89 | 845 | 0 | 615.9 | 246.4 |

Both seeds completed without retries at every client count. At four
clients the longest observed request fell from 2,247 to 161 ms on A
and from 1,480 to 344 ms on B. FIFO scheduling also moved more waiting
time into the middle of the distribution. Median latency rose from
35.9 to 75.7 ms on A and from 47.1 to 144.1 ms on B. Throughput rose
3.2% on A and fell 3.2% on B. There is no consistent throughput gain.
Durable publication remains serial, and a long-running writer can delay
following writers. The socket timeout covers inactivity during I/O,
not execution deadlines or queue waits.

### Volatile control

Compared the same 4f76f99 replay and the updated release on both
frozen workloads. The SQL clock starts after preparation, measures
all replies and includes launch and join. The queue only serves HA
clients and is outside this path. The unchanged Clang -O3 native,
full LTO and profile-guided C controls also include launch and join,
return typed reads and omit SQL formatting and undo. These are the
same 15 rotating rounds and four executables per configuration as in
the prior comparison. Throughput is mixed requests/s. Ratio is indexed
C throughput divided by prepared SQL throughput. These controls cannot
be used to compare durable throughput with volatile C.

| Seed | Workers | CPU | Previous SQL | Current SQL | Change | Wins | Prepare ms | Execute ms | Scan C | Indexed C | Ratio |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 207,921 | 207,473 | +0.15% | 9/15 | 23.168 | 2.892 | 224,518 | 1,188,790 | 5.73× |
| A | 1 | 44 | 209,875 | 209,056 | +0.01% | 8/15 | 23.079 | 2.870 | 227,128 | 1,187,045 | 5.68× |
| A | 2 | 2 | 295,822 | 298,648 | +0.72% | 10/15 | 16.937 | 2.009 | 323,203 | 1,029,935 | 3.45× |
| A | 2 | 44 | 298,916 | 299,736 | +0.65% | 9/15 | 16.691 | 2.002 | 325,050 | 1,017,113 | 3.39× |
| A | 4 | 2 | 496,444 | 481,002 | -2.72% | 4/15 | 12.617 | 1.247 | 259,144 | 746,206 | 1.55× |
| A | 4 | 44 | 520,426 | 514,078 | -0.84% | 5/15 | 11.820 | 1.167 | 312,215 | 967,396 | 1.88× |
| B | 1 | 2 | 207,614 | 207,269 | -0.21% | 6/15 | 23.269 | 2.895 | 223,837 | 1,176,872 | 5.68× |
| B | 1 | 44 | 209,358 | 208,940 | -0.22% | 5/15 | 23.109 | 2.872 | 226,104 | 1,187,536 | 5.68× |
| B | 2 | 2 | 297,659 | 295,551 | -0.77% | 4/15 | 16.839 | 2.030 | 317,162 | 1,041,739 | 3.52× |
| B | 2 | 44 | 296,388 | 296,680 | +0.24% | 10/15 | 16.630 | 2.022 | 302,543 | 1,057,131 | 3.56× |
| B | 4 | 2 | 498,348 | 497,557 | +1.21% | 10/15 | 12.542 | 1.206 | 261,985 | 700,176 | 1.41× |
| B | 4 | 44 | 519,131 | 516,712 | -0.47% | 6/15 | 11.789 | 1.161 | 350,348 | 926,936 | 1.79× |

The new release won 86 of 180 pairs. The median paired difference was
−0.08%. Four-worker SQL reached 481,002–516,712 mixed requests/s and
indexed C reached 700,176–967,396. The volatile control shows no
consistent effect from changing durable writer scheduling.

### Remaining storage work

Traced the first NewOrder in isolation on both seeds with strace,
including all sync workers. Checked the 1,648-byte request and the
579-byte result against the frozen transaction boundaries. Both
releases advanced generation 2 to 3. Every trace had eleven file writes,
fourteen fsync calls and one manifest rename. Application write sizes
were identical across releases, 1,350,426 bytes on A and 1,350,354 on B.
These are bytes passed to file writes, not device traffic.

On A, each replica received 985 bytes for DISTRICT, 47,151 for STOCK,
63,582 for ORDERS, 563,386 for ORDER_LINE and 100 for the catalog.
CURRENT.next used 18 bytes. The two ORDER_LINE copies account for
83.4% of the total for five appended lines. All ten data and catalog
files were synced before the two replica directories, staging manifest,
rename and parent directory sync. Admission avoids redoing failed SQL
but leaves the cost of a successful durable commit intact.

## Bounded append publication, 2026-12-27

Compared the release at 2198133 and the bounded append release with
the same two warehouse traces. The C NewOrder writes one new order
and five new lines into preallocated slots. The durable SQL path
previously encoded and wrote every old order and line on both replicas.
It now verifies the unchanged prefix and writes a cumulative suffix
for each eligible table. It still copies a shared table on first write.

### One durable NewOrder

Traced the live server and all its sync workers using strace. In every
run, the first 1,648-byte request returned the expected 579-byte reply
and advanced generation 2 to 3. These are application file bytes,
including both replicas and the manifest. Device traffic can differ.

| Seed | Previous bytes | Current bytes | Reduction | ORDERS per copy | ORDER_LINE per copy |
|---|---:|---:|---:|---:|---:|
| A | 1,350,426 | 97,068 | 92.8% | 34 | 224 |
| B | 1,350,354 | 97,064 | 92.8% | 32 | 224 |

On A the two update tables still cost 985 and 47,151 bytes per copy.
Each catalog grew from 100 to 131 bytes. All four runs had 11 file
writes, 14 fsync calls and one atomic rename. In the new runs the
two successive replica directory calls alone took about 12.4 ms
combined. A later append rewrites the accumulated suffix. At a quarter
of the base size, the next larger suffix triggers a full rewrite.
The first request does not represent the average bytes per commit.

A separate diagnostic on CPU 44 used the release table type and the
same storage encoder, with the private methods instrumented in a
scratch build at Rust opt-level 2. Checked the source base images and
both encoded outputs byte for byte against the traces. Rotated three
operations over six warmups and 99 measured rounds. Medians in µs
exclude file I/O and checksum computation.

| Seed | Table | Rows before | Shared clone and drop | Full encode | Compare prefix and encode suffix |
|---|---|---:|---:|---:|---:|
| A | ORDERS | 2,000 | 474.6 | 169.2 | 55.1 |
| A | ORDER_LINE | 10,000 | 2,492.2 | 920.1 | 267.1 |
| B | ORDERS | 2,000 | 466.7 | 169.7 | 51.8 |
| B | ORDER_LINE | 10,000 | 2,411.0 | 921.0 | 266.6 |

The clone measurement forces Arc::make_mut while retaining a second
owner and drops the resulting private table in the timer. It includes
the cost of releasing that copy. This identifies further work in
snapshot ownership. It does not isolate the lifetime of a live reader.

### Independent durable requests

Each client count ran once per seed. All 2,400 commits and 1,200 reads
across the six new runs matched the expected replies without retries.
Each primary was killed with an additional private write. The standby
and a cold restart both recovered the nine expected tables at generation
402 without that change. Rates include the 200 reads per run.

| Seed | Clients | Previous req/s | Current req/s | Previous p50 ms | Current p50 ms | Previous p99 ms | Current p99 ms |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 45.01 | 45.25 | 30.7 | 30.2 | 43.7 | 49.0 |
| A | 2 | 44.47 | 44.94 | 61.1 | 59.0 | 83.2 | 91.9 |
| A | 4 | 44.20 | 44.51 | 75.7 | 76.9 | 157.9 | 167.2 |
| B | 1 | 44.17 | 45.22 | 30.6 | 29.8 | 48.7 | 48.4 |
| B | 2 | 35.22 | 45.08 | 62.7 | 59.2 | 132.6 | 89.3 |
| B | 4 | 29.89 | 41.02 | 144.1 | 95.6 | 246.4 | 219.5 |

At four clients A gained 0.7% in throughput but p99 rose by 9.3 ms.
B gained 37.2% and p99 fell by 26.9 ms. The effect varied across
seeds. There is no uniform latency benefit in these single runs.

### Prepared SQL and hand-coded C

Used the same two 600-request traces, checked against the previous
input, transaction boundaries, expected outputs and C binaries with
cmp. The clock starts after SQL preparation. Each fresh process runs one
mixed trace. Each of the 12 configurations rotates the two SQL builds
and the Clang scan and indexed controls for 15 rounds. The CPU column
gives the first allowed CPU. Rates are median mixed requests/s. The
paired percentage compares the two SQL builds. The C controls omit
general SQL formatting and transactional undo. None of these timers
includes a durable commit. These are local, unaudited workloads.

| Seed | Workers | CPU | Previous SQL | Current SQL | Paired change | Wins | Prepare ms | Execute ms | C scan | C indexed | Indexed / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 206,336 | 207,680 | +0.00% | 8/15 | 23.200 | 2.889 | 238,900 | 1,180,524 | 5.68× |
| A | 1 | 44 | 209,444 | 209,302 | +0.03% | 9/15 | 23.112 | 2.867 | 227,128 | 1,185,314 | 5.66× |
| A | 2 | 2 | 296,073 | 297,836 | +0.29% | 9/15 | 16.892 | 2.015 | 304,867 | 1,045,180 | 3.51× |
| A | 2 | 44 | 299,540 | 298,075 | -0.62% | 3/15 | 16.733 | 2.013 | 312,555 | 1,004,354 | 3.37× |
| A | 4 | 2 | 477,949 | 487,878 | +2.13% | 10/15 | 12.556 | 1.230 | 257,143 | 727,314 | 1.49× |
| A | 4 | 44 | 509,292 | 516,888 | +2.64% | 10/15 | 11.772 | 1.161 | 324,673 | 998,675 | 1.93× |
| B | 1 | 2 | 203,519 | 206,476 | +1.64% | 13/15 | 23.354 | 2.906 | 226,354 | 1,184,633 | 5.74× |
| B | 1 | 44 | 205,171 | 208,632 | +1.71% | 14/15 | 23.170 | 2.876 | 226,995 | 1,183,766 | 5.67× |
| B | 2 | 2 | 292,390 | 294,683 | +0.80% | 11/15 | 16.978 | 2.036 | 328,594 | 1,032,990 | 3.51× |
| B | 2 | 44 | 293,983 | 296,476 | +0.90% | 13/15 | 16.705 | 2.024 | 303,077 | 1,040,222 | 3.51× |
| B | 4 | 2 | 489,237 | 502,071 | -1.19% | 7/15 | 12.429 | 1.195 | 291,604 | 710,842 | 1.42× |
| B | 4 | 44 | 514,645 | 519,326 | +0.77% | 10/15 | 11.930 | 1.155 | 344,368 | 924,874 | 1.78× |

The new build won 117 of 180 paired SQL comparisons, with a median
paired change of +0.78%. The volatile replay never calls the changed
storage path. Do not attribute that difference to append publication.
At four workers indexed C was 1.42–1.93 times as fast as prepared SQL.

### Mapped client retest with bounded appends

Repeated the [direct client experiment](#direct-shared-memory-client)
twice on the new binary. Reversed the first connection and CPU order
in the second run. The server was pinned to CPU 2. The stream reused a
buffer. The mapped client validated and checksummed the read-only view
before ACK without creating a private body buffer. Each percentage is
the median paired elapsed change over 15 rounds including SQL and
consumption. Negative means faster with negotiation.

| Bytes | Client CPU | First run | Reversed | Negotiated wins out of 30 |
|---:|---:|---:|---:|---:|
| 6,020 | 3 | −0.70% | +0.09% | 19 |
| 6,020 | 44 | +0.18% | +0.90% | 12 |
| 96,036 | 3 | −19.55% | −15.70% | 30 |
| 96,036 | 44 | −11.55% | −13.12% | 30 |
| 384,084 | 3 | −27.37% | −26.20% | 30 |
| 384,084 | 44 | −14.40% | −14.27% | 30 |
| 1,536,277 | 3 | −0.46% | +7.48% | 13 |
| 1,536,277 | 44 | +10.19% | +3.31% | 0 |

Both sessions sent the smallest control inline. For the largest reply
the previous binary reproduced the variation, with −0.75% and +7.32%
on CPU 3, +10.60% and +3.77% on CPU 44. A 512 KiB slot would map
both intermediate sizes and keep the largest transfer on the stream.
The server still copies completed output once. In a separate kill test
with an outstanding mapped reply of 72,046 bytes and an open write in
another session, recovery returned the exact 72,031-byte committed
result in a new slot. The old mapping stayed unchanged.

## Replica directory synchronization, 2026-12-27

Compared 773be03 against the same two warehouse traces with a writer
that remembers whether it has established the replica filenames locally.
In each full trace a separate process sent 400 independent writes and
200 reads. Traced the release servers and their helper threads. Verified
each reply against its expected byte range and the final generation 402.
Parsed every publication between acquisition and release of the lock.

| Per 400 commits, each seed | Previous | Current |
|---|---:|---:|
| Data and catalog file syncs | 3,800 | 3,800 |
| Replica directory syncs | 800 | 10 |
| Temporary manifest syncs | 400 | 400 |
| Root syncs after rename | 400 | 400 |
| All fsync calls | 5,400 | 4,610 |
| Sync worker starts | 3,400 | 3,405 |

Both seeds created names at commits 1, 2, 201, 202 and 301. On each
other commit the inactive files opened without O_CREAT. Every modified
file had a matching successful sync. The trace verified mirrored
filenames, completion before required directory syncs, staging only
after those calls returned, manifest sync before rename and parent
sync before unlocking. Publication still requires a directory barrier
on the first commit after startup or takeover even if all slots exist.

### Why overlap alone was insufficient

The old serial directory pair took 12.33 and 12.28 ms in the two
isolated first-NewOrder traces. In the final build the calls overlapped
for 5.83 and 5.80 ms but the pair still took 12.13 and 11.93 ms on
the same ext4 device. The extra clone3 syscall cost 81 and 87 µs
under strace. The first request still wrote 97,068 and 97,064 bytes
and completed 14 syncs. The two simultaneous directory calls may
benefit separate devices. This host did not establish such a gain.

A preliminary build that only overlapped the two calls won two of
eight paired medians for requests 3–32. Subsequent work focused on
avoiding redundant directory calls after establishing both slot names.
The interpretation uses the distinction between file and directory
durability in the Linux [fsync documentation](https://man7.org/linux/man-pages/man2/fsync.2.html)
and the [open flags](https://man7.org/linux/man-pages/man2/open.2.html).
It assumes exclusive management of the directory by the service.

With one spare descriptor, the first NewOrder released each synced
handle before opening the next. In another run all ten helper starts
returned EAGAIN. Both returned the expected result and completed all
14 required syncs serially. A separate traced takeover after primary
death synced both directories in generation 4, reused the names in
generation 5 and recovered only IDs 1, 2 and 3. The private ID 42
did not reappear.

With tracing enabled, NewOrders 3–200 spent a median 12.43 and 12.50 ms
from first data sync entry to last file completion on seeds A and B.
Their median sums for temporary manifest and root sync were 12.15 and
12.20 ms. They started nine sync workers each. The corresponding
median sums of clone3 syscall durations were 1.04 and 1.08 ms.
Those syscall intervals can overlap useful work. Tracing also changes
timing. Use the separate untraced results below for throughput.

### Independent durable requests

Each client count ran once per seed. All 2,400 commits and 1,200 reads
across the six new runs matched the expected replies without retries.
Each primary was killed with an additional private write. The standby
and a cold restart both recovered the nine expected tables at generation
402 without that change. Rates include the 200 reads per run.

| Seed | Clients | Previous req/s | Current req/s | Previous p50 ms | Current p50 ms | Previous p99 ms | Current p99 ms |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 45.25 | 46.57 | 30.2 | 29.5 | 49.0 | 42.9 |
| A | 2 | 44.94 | 45.03 | 59.0 | 61.1 | 91.9 | 84.7 |
| A | 4 | 44.51 | 45.33 | 76.9 | 71.0 | 167.2 | 152.2 |
| B | 1 | 45.22 | 45.87 | 29.8 | 30.0 | 48.4 | 44.3 |
| B | 2 | 45.08 | 44.26 | 59.2 | 61.6 | 89.3 | 82.2 |
| B | 4 | 41.02 | 45.72 | 95.6 | 90.4 | 219.5 | 157.2 |

All six p99 values were lower in these runs. Four clients improved
throughput by 1.8% on A and 11.5% on B. Two clients on B lost 1.8%.
These are individual runs of the full mix. A lower syscall count
does not imply a proportional throughput improvement.

### Prepared SQL and hand-coded C

Used the same two 600-request traces, checked against the previous
input, transaction boundaries, expected outputs and C binaries with
cmp. The clock starts after SQL preparation. Each fresh process runs one
mixed trace. Each of the 12 configurations rotates the two SQL builds
and the Clang scan and indexed controls for 15 rounds. The CPU column
gives the first allowed CPU. Rates are median mixed requests/s. The
paired percentage compares the two SQL builds. The C controls omit
general SQL formatting and transactional undo. None of these timers
includes a durable commit. These are local, unaudited workloads.

| Seed | Workers | CPU | Previous SQL | Current SQL | Paired change | Wins | Prepare ms | Execute ms | C scan | C indexed | Indexed / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 207,189 | 201,408 | -3.13% | 1/15 | 23.155 | 2.979 | 220,819 | 1,169,951 | 5.81× |
| A | 1 | 44 | 209,144 | 201,606 | -3.31% | 0/15 | 23.000 | 2.976 | 236,485 | 1,196,363 | 5.93× |
| A | 2 | 2 | 259,722 | 246,081 | -1.75% | 5/15 | 18.673 | 2.438 | 291,296 | 928,035 | 3.77× |
| A | 2 | 44 | 297,204 | 288,331 | -2.99% | 1/15 | 16.701 | 2.081 | 310,104 | 997,936 | 3.46× |
| A | 4 | 2 | 454,754 | 441,664 | -2.88% | 6/15 | 13.222 | 1.358 | 244,916 | 707,888 | 1.60× |
| A | 4 | 44 | 503,846 | 498,690 | -1.13% | 4/15 | 11.825 | 1.203 | 293,228 | 971,169 | 1.95× |
| B | 1 | 2 | 206,882 | 207,216 | +0.17% | 8/15 | 23.295 | 2.896 | 230,583 | 1,199,436 | 5.79× |
| B | 1 | 44 | 209,314 | 209,639 | +0.11% | 8/15 | 23.157 | 2.862 | 229,307 | 1,188,178 | 5.67× |
| B | 2 | 2 | 291,757 | 290,672 | +1.97% | 10/15 | 17.038 | 2.064 | 333,219 | 1,021,184 | 3.51× |
| B | 2 | 44 | 296,640 | 295,914 | -0.01% | 7/15 | 16.729 | 2.028 | 291,051 | 1,047,848 | 3.54× |
| B | 4 | 2 | 462,447 | 479,190 | +2.06% | 8/15 | 14.089 | 1.252 | 257,518 | 681,499 | 1.42× |
| B | 4 | 44 | 507,546 | 514,780 | +1.02% | 10/15 | 11.814 | 1.166 | 330,585 | 935,902 | 1.82× |

The standalone volatile SQL runners from both releases compared
byte-for-byte equal on both seeds. The storage change affects durable
publication. The nominal new label won 68 of 180 pairs with a median
difference of −0.98%. Differences between byte-identical SQL programs
cannot establish an execution regression or gain from this change.
Indexed C remained 1.42–1.95 times as fast as the current SQL label
at four workers.

A separate control kept argv[0] constant and rotated all four identical
files against each input on CPUs 2 and 44, twelve rounds each. On B
and CPU 2, even file medians ranged from 122,827 to 144,452 at one
worker. On B and CPU 44 they ranged from 204,039 to 212,196.
The host was shared and conditions varied between experiments.
Retain the raw results and compare the two storage binaries separately.

### Alternating durable NewOrders

Alternated the prior and new servers in eight pairs per dataset and
standby configuration, each starting with a fresh database and the same
load. Each server executed the first 32 NewOrders over a persistent
socket. Verified every reply, generation 34 and 10,160 order lines.
The first two requests established the slot names. For each server
run, took the median elapsed time for requests 3–32. The table reports
the median of the eight run medians and the median paired elapsed
change. A negative change means a faster new build.

| Seed | Warm standby | Previous ms | Current ms | Paired change | Faster pairs |
|---|---|---:|---:|---:|---:|
| A | No | 27.752 | 27.792 | −0.37% | 5/8 |
| B | No | 28.207 | 27.888 | −1.25% | 6/8 |
| A | Yes | 30.013 | 29.913 | −1.30% | 6/8 |
| B | Yes | 43.583 | 42.486 | −3.17% | 6/8 |

The savings were smaller than the traced directory durations suggested.
A separate observation sampled the writer thread's Linux syscall and
descriptor during requests 3–32 on A, twice per build in reverse order
without strace or a standby. Replica directories accounted for 2.7%
and 4.8% of the old writer samples and none of the new ones. On the
new build, data or catalog file syncs accounted for 45–46% and the
manifest and root syncs together for another 46%. These are sample
fractions from the calling thread, not CPU use or an attribution of
all helper work. The host was busier during this diagnostic. No
individual timing was discarded.

## Small paired equality probes, 2026-12-27

The indexed C implementation uses a validated district slot. Prepared
SQL executed a native predicate for all ten districts on every access.
The cutoff for creating a lazy index was 64 rows. The district table
shares a worker with ORDER_LINE and WAREHOUSE. Avoiding nine unnecessary
visits per statement speeds this worker without changing the schedule.

### Where the worker spent time

Used two matched instrumented builds with the same flags as the earlier
M39ac2 diagnostic. Ran 11 fresh processes per build, seed, CPU mask and
instrumentation level, 176 in total. Each process checked the complete
replay. The first level records per-table elapsed time, thread CPU and
scheduler switches. The second also times individual phases and counts
calls. Phase timers include overhead and some are nested. Do not sum
them or compare them directly with uninstrumented release latencies.

| Seed | CPUs | DISTRICT elapsed µs before → after | CPU µs before → after | Update predicate µs before → after |
|---|---|---:|---:|---:|
| A | 2–5 | 331.6 → 226.7 | 330.6 → 225.7 | 139.9 → 15.5 |
| A | 44–47 | 304.2 → 217.4 | 303.3 → 216.5 | 142.8 → 14.7 |
| B | 2–5 | 323.2 → 212.8 | 322.3 → 211.9 | 141.8 → 14.5 |
| B | 44–47 | 305.9 → 217.2 | 305.0 → 216.3 | 145.3 → 14.8 |

The measured 300 updates made 3,000 predicate calls before and 300
after. The first level recorded no involuntary switch during DISTRICT
before and one in 44 runs after. Thread CPU fell along with elapsed
time. Other workers can still determine completion time.

On ORDER_LINE, the original per-phase medians across the four conditions
were 201–212 µs for the first index build, 45–57 µs validating 1,000
inserted lines, 22–23 µs publishing those inserts and 7–8 µs recording
their replies. The 500 matched update rows cost 33–36 µs in predicates,
45–52 µs staging assignments, 21–22 µs validating required columns and
12–13 µs swapping values and saving undo. The 100 update replies took
4–9 µs. The prepared inserts already move their row buffers. No change
to row ownership or rollback was needed.

### Choosing the floor

Compared scanning against enabling paired indexes down to two rows
in isolated builds. Used dense IDs, a constant second key and a third
numeric payload. Each group of four statements updates three rows
separately and selects one. Each run took the median of 65 executions
per size and batch length, or 15 executions for 400 statements. All
statements were freshly prepared outside the measured interval. Checked
every reply. Alternated build order for ten pairs on each CPU. Entries
are median paired reductions in execution time, CPU 2 / CPU 44.

| Rows | One update | Four statements | 32 statements | 400 statements |
|---:|---:|---:|---:|---:|
| 2 | −1.6 / −1.0% | −1.1 / −1.3% | −1.2 / −1.2% | −0.2 / +0.3% |
| 4 | −1.3 / −0.5% | +0.2 / +0.5% | +6.4 / +7.7% | +15.2 / +15.6% |
| 6 | −3.1 / −0.7% | +0.4 / +1.5% | +13.3 / +14.1% | +28.5 / +28.9% |
| 8 | −1.7 / −0.1% | +1.9 / +3.4% | +19.4 / +19.9% | +35.4 / +35.5% |
| 10 | +0.2 / −0.3% | +3.7 / +4.0% | +23.1 / +24.0% | +40.6 / +41.1% |
| 16 | +0.9 / +0.7% | +8.0 / +7.3% | +33.8 / +33.9% | +53.8 / +54.1% |
| 63 | +7.0 / +7.1% | +27.0 / +28.0% | +67.4 / +67.7% | +82.5 / +82.7% |

Eight was the smallest tested size with over 1% improvement on both
placements at four statements. One-off writes can cost more. Cardinality
and key distribution matter. A single equality, uniqueness proof or
packed count still has the original 64-row threshold. The native
predicate checks every candidate, including when the second key is
constant and the index only narrows the first key.

### Prepared SQL and hand-coded C

The same frozen seeds A and B drive 600 requests per run with 4,851
or 4,852 SQL statements. Compare the release before this change with
the new release and both 257a9c2 C paths. Clang uses -O3, native tuning,
full LTO and profile feedback from the four-worker runs. C validates
its layout and prepares its schedule and initial index ahead of time.
SQL parses, binds and compiles machine code ahead of time. The execution
clock includes worker startup, lazy SQL indexes, undo, replies and
binding destruction. C emits typed results and lacks SQL transaction
management. Each SQL process verifies the initial image, every reply,
the reads and the final nine tables. C checks reads and final tables.
These are volatile mixed requests/s in an adapted workload. Independent
durable requests are timed separately.

The starting CPU identifies a contiguous worker mask. Four workers
starting at 2 span two L3 domains, while 44–47 share one. Rotate the
four programs for 15 rounds for each seed, worker count and placement,
720 fresh processes. Report medians and paired throughput changes.

| Seed | Workers | CPU | Previous SQL | Current SQL | Paired change | Wins | Prepare ms | Execute ms | C scan | C indexed | Indexed / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 146,359 | 172,831 | +4.15% | 13/15 | 25.332 | 3.472 | 171,603 | 888,926 | 5.14× |
| A | 1 | 44 | 207,180 | 214,139 | +3.43% | 15/15 | 22.586 | 2.802 | 225,366 | 1,215,660 | 5.68× |
| A | 2 | 2 | 205,875 | 219,167 | +3.90% | 9/15 | 22.717 | 2.738 | 207,202 | 817,711 | 3.73× |
| A | 2 | 44 | 294,650 | 306,216 | +3.30% | 14/15 | 16.561 | 1.959 | 294,732 | 1,027,425 | 3.36× |
| A | 4 | 2 | 373,098 | 259,908 | -1.38% | 7/15 | 18.230 | 2.309 | 262,049 | 638,586 | 2.46× |
| A | 4 | 44 | 503,611 | 528,627 | +3.22% | 12/15 | 11.907 | 1.135 | 318,565 | 964,835 | 1.83× |
| B | 1 | 2 | 195,574 | 199,238 | +3.38% | 10/15 | 24.085 | 3.011 | 216,190 | 1,060,597 | 5.32× |
| B | 1 | 44 | 208,166 | 214,165 | +2.78% | 15/15 | 23.113 | 2.802 | 225,494 | 1,179,248 | 5.51× |
| B | 2 | 2 | 288,395 | 283,614 | +3.29% | 11/15 | 17.576 | 2.116 | 302,807 | 959,147 | 3.38× |
| B | 2 | 44 | 296,480 | 307,949 | +3.43% | 15/15 | 16.665 | 1.948 | 318,290 | 1,051,895 | 3.42× |
| B | 4 | 2 | 488,549 | 493,705 | +0.11% | 8/15 | 12.601 | 1.215 | 264,038 | 715,762 | 1.45× |
| B | 4 | 44 | 516,277 | 530,430 | +3.39% | 14/15 | 11.812 | 1.131 | 356,604 | 910,705 | 1.72× |

The current release won 143 of 180 pairs, with a median paired change
of +3.25%. At four workers on CPUs 44–47 indexed C still delivered
1.72–1.83 times the SQL rate. CPU 2 on seed A was variable. At four
workers the ratio of the separate medians is much worse than the
median paired difference. The latter compares runs in the same round.

### Independent durable requests

The initial paired-probe change targets volatile execution. Check
durability independently with 400 commits and 200 reads per condition.
These are consecutive milestone runs. A client waits for its own
transaction response. The measurement includes publication and syncs.

| Seed | Clients | Previous req/s | Current req/s | Prior retries | Current retries | Prior p99 ms | Current p99 ms |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 46.57 | 47.09 | 0 | 0 | 42.9 | 40.5 |
| A | 2 | 45.03 | 45.77 | 0 | 0 | 84.7 | 79.9 |
| A | 4 | 45.33 | 46.45 | 0 | 0 | 152.2 | 151.6 |
| B | 1 | 45.87 | 46.06 | 0 | 0 | 44.3 | 43.6 |
| B | 2 | 44.26 | 45.91 | 0 | 0 | 82.2 | 80.2 |
| B | 4 | 45.72 | 39.88 | 0 | 0 | 157.2 | 214.5 |

All six configurations recovered nine tables at generation 402 with
zero retries. The four-client B slowdown did not repeat in a separate
old–new–new–old run of the same 600 requests with the same standby,
promotion and cold-start checks. Rates were 40.40, 45.08, 45.59 and
41.74 requests/s, respectively. Each run recovered all nine tables.
There is no reliable durable speedup estimate from these samples.

### Allocation and syscall checks

Both seeds passed the cost harness. Execution allocated 1,855 times
at one worker and 1,884 at four, with 48 growths each. That is one
additional allocation per batch compared with the previous reported
counts. The first district lookup collects a temporary coordinate
vector. A single worker issued 24 munmap calls and no other system
calls during the measured interval. Four workers issued 100 calls
on A and 98 on B, including three thread starts and no executable
publications. In the 16 × 1,024-row projection control, a warm reply
buffer requested 977 bytes across nine allocations and no growth.
The cold path requested 1,526,771 bytes with five growths. Each warm
run released two mappings, with no system call per result row.

### Balanced SQL repeat

The noisy CPU 2 result prompted a separate 720-process run comparing
the same SQL executables. Each went first 15 times per condition. No
samples were excluded.

| Seed | Workers | CPU | Previous req/s | Current req/s | Paired change | Wins |
|---|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 208,354 | 215,454 | +3.73% | 30/30 |
| A | 1 | 44 | 209,924 | 215,819 | +2.89% | 29/30 |
| A | 2 | 2 | 298,053 | 309,346 | +3.74% | 27/30 |
| A | 2 | 44 | 299,191 | 310,889 | +3.75% | 29/30 |
| A | 4 | 2 | 482,787 | 496,984 | +0.67% | 16/30 |
| A | 4 | 44 | 504,666 | 531,616 | +5.30% | 25/30 |
| B | 1 | 2 | 208,380 | 214,978 | +3.13% | 29/30 |
| B | 1 | 44 | 209,741 | 216,998 | +3.28% | 29/30 |
| B | 2 | 2 | 298,532 | 308,412 | +3.71% | 26/30 |
| B | 2 | 44 | 299,644 | 310,712 | +4.06% | 30/30 |
| B | 4 | 2 | 496,948 | 501,505 | +0.70% | 16/30 |
| B | 4 | 44 | 516,535 | 531,860 | +2.11% | 24/30 |

Across 120 pairs per worker count, median gains were 3.20%, 3.75%
and 2.15% at one, two and four workers. The respective win counts
were 117, 112 and 81. Four workers on CPUs 2–5 won 16 of 30 pairs
on each seed. That placement remains inconclusive.

### Release recheck after I20 transaction command handling

The session command fix runs before statement parsing. Prepared batch
execution retains the same timing boundaries. Repeated the 720-process
comparison against the original pre-probe binary and unchanged Clang
executables. Checked that the frozen workload, initial data and expected
results matched the preceding run. These numbers include both changes.

| Seed | Workers | CPU | Previous SQL | Current SQL | Paired change | Wins | Prepare ms | Execute ms | C scan | C indexed | Indexed / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 207,606 | 213,143 | +3.11% | 14/15 | 23.170 | 2.815 | 218,278 | 1,147,952 | 5.39× |
| A | 1 | 44 | 209,100 | 216,377 | +3.84% | 14/15 | 22.893 | 2.773 | 226,388 | 1,183,362 | 5.47× |
| A | 2 | 2 | 296,584 | 308,328 | +4.28% | 15/15 | 16.970 | 1.946 | 320,877 | 1,013,250 | 3.29× |
| A | 2 | 44 | 299,482 | 311,135 | +3.92% | 15/15 | 16.603 | 1.928 | 290,527 | 1,034,445 | 3.32× |
| A | 4 | 2 | 455,150 | 477,445 | +0.36% | 9/15 | 13.286 | 1.257 | 240,448 | 719,561 | 1.51× |
| A | 4 | 44 | 514,937 | 529,718 | +2.85% | 14/15 | 11.712 | 1.133 | 320,989 | 950,179 | 1.79× |
| B | 1 | 2 | 189,091 | 196,935 | +3.34% | 14/15 | 24.362 | 3.047 | 216,274 | 1,097,139 | 5.57× |
| B | 1 | 44 | 208,340 | 215,396 | +3.38% | 15/15 | 22.985 | 2.786 | 223,240 | 1,182,662 | 5.49× |
| B | 2 | 2 | 294,522 | 305,237 | +3.84% | 13/15 | 17.019 | 1.966 | 318,965 | 1,043,313 | 3.42× |
| B | 2 | 44 | 296,560 | 306,378 | +3.74% | 15/15 | 16.645 | 1.958 | 303,063 | 1,044,932 | 3.41× |
| B | 4 | 2 | 469,679 | 482,395 | -2.85% | 7/15 | 12.462 | 1.244 | 256,025 | 655,839 | 1.36× |
| B | 4 | 44 | 515,500 | 521,852 | +1.50% | 9/15 | 11.577 | 1.150 | 338,956 | 936,054 | 1.79× |

The final build won 154 of 180 pairs. Median paired throughput rose
3.42%. Four workers on CPUs 44–47 delivered 521,852–529,718 prepared
requests/s. Indexed C remained 1.79 times as fast. On CPUs 2–5 the
paired four-worker results were +0.36% and −2.85%. Keep the placement
sensitivity visible. Independent durable runs with one, two and four
clients reached 46.31, 46.27 and 45.41 requests/s for A and 45.84,
45.61 and 45.85 for B. All 2,400 commits and 1,200 reads completed
without retries. Every case recovered all nine tables at generation 402.

## Reusing verified order within an index, 2026-12-27

The C reference checks the order layout and keeps a latest-order
position and a pending-order queue. Prepared SQL must also support
ties, arbitrary key layouts, nullable sort values and a predicate
that changes between statements. It previously proved sorted order
again for every eligible first-row query. Now the versioned index
remembers which groups have passed the numeric ordering check. The
native filter always checks the live rows. The optimization stores
no copy of a result row and no previously selected winner.

### Measured worker costs

Timed a separate diagnostic build before and after the change on A
and B. For each build, seed and CPU mask, ran 11 fresh processes
timing table groups and 11 more with nested timers and counts. Every
run checked the initial image, reads, replies and final tables.
The detailed timers add overhead. Times in the table are medians in
µs. The ordering interval includes proof lookup and the original
monotonicity check when needed. The three index builds are separate.

| Seed | CPUs | ORDERS elapsed before → after | Ordering before → after | Prior index builds | Prior native ordered work |
|---|---|---:|---:|---:|---:|
| A | 2–5 | 629.0 → 615.5 | 74.3 → 18.6 | 192.0 | 145.2 |
| A | 44–47 | 607.5 → 574.7 | 61.2 → 18.3 | 176.6 | 110.6 |
| B | 2–5 | 783.6 → 603.6 | 73.1 → 18.9 | 207.3 | 148.1 |
| B | 44–47 | 608.9 → 568.5 | 61.3 → 18.3 | 179.4 | 114.5 |

Positions submitted to the monotonicity check dropped from 22,036
to 2,265 on A and 22,018 to 2,264 on B. This counts the full input
length even when a check exits early. Native predicates still visited
2,920 and 3,029 candidates. In a separate exact counter test, five
reads of two sorted 64-row groups examined 128 sort values instead
of 320. A payload edit changed the winning row while retaining the
proof. Changing priority or appending a better value changed the winner
and forced fresh verification.

On CPUs 44–47 the original ORDERS index builds for order ID, district
and customer took 62, 34 and 79 µs on A and 65, 34 and 80 µs on B.
The 2,100-statement STOCK worker required 908 and 902 µs before and
940 and 928 µs after. It does not request ordering. Its diagnostic
changes were mixed across CPU masks. On A its initial 1,000 updates
spent 102 µs in setup, 103 µs staging values, 50 µs in required-field
validation and 119 µs dropping bound expressions. These totals include
timer cost. On CPUs 2–5 the time spent descheduled varied, including
a STOCK median of 1,326 µs elapsed versus 1,149 µs CPU before the
change. Use the paired uninstrumented release results for throughput.

### Prepared execution against hand-coded C

Both seeds use the previous release's exact workload, results and
Clang C executables. The driver runs 600 mixed requests per process
with 4,851 or 4,852 SQL statements. Preparation includes parsing,
binding and native compilation. Execution includes worker startup,
lazy indexes, undo, reply production and binding destruction. Indexed
C prepares its initial indexes and schedule outside execution and
produces typed results without SQL formatting or transactional undo.
Clang uses -O3, native CPU tuning, full LTO and profile feedback.

Rotated the previous and current release and both C modes for 15
rounds per seed, worker count and placement. Checked 720 fresh
processes. Rates are medians in volatile requests/s. Paired changes
and wins compare the two SQL releases within each round. Four workers
on CPUs 2–5 span two L3 domains. CPUs 44–47 share one.

| Seed | Workers | CPU | Previous SQL | Current SQL | Paired change | Wins | Prepare ms | Execute ms | C scan | C indexed | Indexed / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 213,806 | 215,779 | +1.46% | 10/15 | 23.629 | 2.781 | 214,874 | 1,143,288 | 5.30× |
| A | 1 | 44 | 214,946 | 219,235 | +1.82% | 15/15 | 23.067 | 2.737 | 225,072 | 1,190,918 | 5.43× |
| A | 2 | 2 | 306,716 | 312,983 | +1.63% | 11/15 | 17.304 | 1.917 | 322,473 | 993,603 | 3.17× |
| A | 2 | 44 | 308,496 | 319,502 | +3.18% | 15/15 | 16.643 | 1.878 | 290,037 | 1,020,578 | 3.19× |
| A | 4 | 2 | 502,821 | 506,950 | +0.91% | 8/15 | 12.724 | 1.184 | 270,265 | 724,387 | 1.43× |
| A | 4 | 44 | 531,243 | 553,638 | +4.36% | 14/15 | 11.745 | 1.084 | 322,897 | 980,475 | 1.77× |
| B | 1 | 2 | 213,208 | 216,166 | +0.73% | 10/15 | 23.418 | 2.776 | 231,055 | 1,164,065 | 5.39× |
| B | 1 | 44 | 215,744 | 219,014 | +1.46% | 15/15 | 23.103 | 2.740 | 220,767 | 1,185,541 | 5.41× |
| B | 2 | 2 | 308,020 | 317,700 | +3.97% | 13/15 | 17.031 | 1.889 | 326,871 | 1,028,498 | 3.24× |
| B | 2 | 44 | 310,238 | 320,430 | +3.04% | 15/15 | 16.621 | 1.872 | 317,594 | 1,047,367 | 3.27× |
| B | 4 | 2 | 488,829 | 486,395 | +1.42% | 9/15 | 13.513 | 1.234 | 267,336 | 710,473 | 1.46× |
| B | 4 | 44 | 527,447 | 549,810 | +4.01% | 15/15 | 11.801 | 1.091 | 367,482 | 925,457 | 1.68× |

Prepared SQL won 150 of 180 pairs. Median paired throughput rose
2.29%. On CPUs 44–47 four workers improved 4.36% and 4.01%. Indexed
C remained 1.77 and 1.68 times as fast. On CPUs 2–5 SQL won just 8
and 9 of 15 pairs. Seed B had a lower separate median despite a
positive paired median. No reliable four-worker win on that mask.

Across the 4,851 and 4,852 statement traces, the execution meter counted
1,856 allocations, 50 reallocations and 24 munmap calls with one worker.
Four workers used 1,885 allocations and 50 reallocations, with 98 and
96 total calls including thread setup. The proof list cost one allocation
and two growths per batch. No code publication or per-row syscall appeared.

The separate durable run committed 400 transactions and checked 200
reads per seed and concurrency (1, 2, 4 clients). All six runs had zero
conflicts. All nine tables matched after promotion and restart at
generation 402. Four-client A/B throughput was 46.00/44.03 requests/s
and p99 was 158.4/162.8 ms. These figures include durable publication.

A separate row control used all six permutations of ae166a2, 10d1975
and the new release five times per CPU, with 16 prepared statements
on 1,024 rows. The rebuilt 10d1975 server and replay matched the saved
binaries byte for byte. Against 10d1975 on CPUs 2/44, median paired
throughput changed +5.08/+5.07% for two-column projection and
+1.30/+2.29% for reuse. Reuse was still down 10.68/12.58% from ae166a2.
Counts on groups of four changed −2.39/−5.72% against 10d1975.
The group sample on CPU 44 took 25.6 µs versus 24.2 µs. These small
controls include index construction. See I21 for open follow-up.

## Single-query projection and mapped replies, 2026-12-27

M39ab5c reuses prepared projection's text destination for eligible
ordinary SELECTs. It borrows text from the source row during output.
The server owns the completed string. A shared client still gets one
authorized copy of the result in its private slot. The client consumes
that mapping without a separate socket payload buffer. This keeps
uncommitted work from a rejected statement out of the mapping.

### Prepared warehouse control

These batches already used the native text destination. This is a
regression control. Compare execution of 600 mixed requests after
preparation with the same scan and indexed Clang C binaries as in
M39ac2d. Both input sets and expected outputs were identical. The
execution timer includes all workers. The two timing columns are
separate medians in milliseconds. The other numbers are requests/s.
These are volatile workload measurements, outside the durable service.

| Seed | Workers | First CPU | e785bf1 | Current | Paired change | Wins | Prepare ms | Execute ms | C scan | C indexed | C / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 217,459 | 219,395 | +1.04% | 12/15 | 22.929 | 2.735 | 227,075 | 1,180,700 | 5.38× |
| A | 1 | 44 | 219,403 | 221,812 | +0.96% | 14/15 | 22.763 | 2.705 | 226,090 | 1,198,107 | 5.40× |
| A | 2 | 2 | 317,795 | 318,814 | +0.12% | 9/15 | 16.904 | 1.882 | 329,849 | 1,001,909 | 3.14× |
| A | 2 | 44 | 319,523 | 322,051 | +1.09% | 10/15 | 16.619 | 1.863 | 322,462 | 1,020,398 | 3.17× |
| A | 4 | 2 | 513,092 | 514,406 | +0.44% | 9/15 | 12.417 | 1.166 | 265,535 | 732,360 | 1.42× |
| A | 4 | 44 | 540,074 | 546,816 | +1.89% | 10/15 | 11.670 | 1.097 | 323,745 | 933,138 | 1.71× |
| B | 1 | 2 | 217,587 | 218,288 | +0.37% | 11/15 | 23.020 | 2.749 | 226,355 | 1,190,202 | 5.45× |
| B | 1 | 44 | 219,378 | 219,782 | +0.26% | 11/15 | 22.897 | 2.730 | 227,555 | 1,178,631 | 5.36× |
| B | 2 | 2 | 319,252 | 316,978 | -0.39% | 5/15 | 16.805 | 1.893 | 325,324 | 1,051,390 | 3.32× |
| B | 2 | 44 | 316,649 | 317,848 | +0.72% | 11/15 | 16.549 | 1.888 | 304,384 | 1,050,155 | 3.30× |
| B | 4 | 2 | 502,919 | 509,734 | +2.30% | 11/15 | 12.410 | 1.177 | 262,740 | 707,743 | 1.39× |
| B | 4 | 44 | 551,448 | 555,139 | +0.74% | 8/15 | 11.752 | 1.081 | 347,043 | 935,441 | 1.69× |

Across 180 pairs the median change was +0.68%, with 121 wins. The
four-worker indexed reference ran 1.39–1.71 times as fast. It uses
typed operations and omits SQL reply formatting and rollback machinery.
Do not infer a prepared execution speedup from the standalone change.

### Single-statement checks

The two release servers negotiated a 2 MiB read-only slot. In three
sessions with 76,948, 76,949 and 2,097,152 byte limits they produced
identical headers, bytes and errors on 463 requests per server.
Inputs exercised 16 projection widths and nine result counts with
UTF-8 text, NULLs, ORDER BY, COUNT, DISTINCT and rollback. One byte
below the 76,949-byte result, a rejected query invalidated its open
transaction and the next statement returned ORA-02091 until rollback.
The exact limit returned every byte in the mapping. A separate 25-byte
case visited one row instead of all 128 before rejecting the reply.

In the durable warehouse tests, both seeds at one, two and four clients
recovered all nine tables at generation 402 after 400 commits and 200
reads per run. There were zero conflicts. At four clients A reached
45.50 requests/s with 156 ms p99 latency. B reached 31.97 requests/s
with 232 ms p99 latency. The runs used separate time windows. These
measurements cannot isolate a change in durable publication speed.

### Allocation and syscall controls

Run tests/benchmark/tpcc/costs.sh on the checked trace. The single_text
phase executes an already parsed ordinary statement with binding and
formatting included. The text phase measures the distinct typed rows
API. Each size returns a total of 65,536 fixed-width text cells.
The separate counting allocator includes statement setup and drop.
Both seeds passed the allocation and syscall guards.

| Rows per statement | Statements | Old allocations | New allocations | Old reallocations | New reallocations | New syscalls |
|---:|---:|---:|---:|---:|---:|---:|
| 64 | 1,024 | 145,408 | 11,264 | 7,168 | 3,072 | 0 |
| 256 | 256 | 134,656 | 2,816 | 2,304 | 768 | 0 |
| 1,024 | 64 | 131,968 | 704 | 704 | 192 | 0 |

The measured cost is now 11 allocations and 3 growths per statement
at each size. The 1,024-row case allocated 1,622,656 bytes across all
64 queries, down from 7,582,144. This excludes socket I/O.

The unmetered comparison alternated the two builds 20 times per CPU.
The median paired ratio for single_text at 1,024 rows was 2.87× on
CPU 2 and 2.86× on CPU 44. The old and new medians for 64 executions
were 6.27/2.19 ms and 6.33/2.25 ms. Typed text throughput changed
+0.63/+0.45%. Prepared four-match counts changed +0.08/−0.74%.
Reused two-column projection changed +31.82/+31.80%. Its code path
was not the target of this change. Keep I21 open for layout controls.

### Direct local client

Use the 256-row Seoul text fixture and persistent client from the
[native shared reply experiment](#native-shared-reply-service-2026-12-27).
The two release servers shared CPU 2. The client used one connection
per server and mode. Each group of four ran in all 24 permutations,
with 256, 128, 48 and 24 queries per sample as reply size increased.
Each request includes SQL parsing, execution and full CRC32 consumption.
The socket client reuses a buffer. The shared client checksums a view
and acknowledges it. Warmup also compared all bytes. The 6,020-byte
control always uses the socket. A 2 MiB mapping was negotiated once.

Median microseconds per request, with paired elapsed changes. Negative
is faster. The first two deltas compare releases within one transport.
The last delta and wins compare the new mapping with the new socket.
Socket connected first on CPU 3 and second on CPU 44.

| Bytes | CPU | Old socket | New socket | Change | Old negotiated | New negotiated | Change | New vs socket | Wins |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 6,020 | 3 | 29.36 | 29.14 | -0.71% | 29.16 | 28.82 | -1.28% | -1.14% | 20/24 |
| 6,020 | 44 | 33.90 | 33.87 | -0.29% | 34.27 | 33.95 | -0.91% | +0.67% | 6/24 |
| 96,036 | 3 | 66.76 | 62.85 | -5.98% | 52.97 | 49.89 | -5.85% | -20.67% | 24/24 |
| 96,036 | 44 | 75.78 | 72.94 | -3.71% | 68.75 | 65.45 | -4.84% | -10.00% | 24/24 |
| 384,084 | 3 | 203.82 | 189.24 | -7.24% | 140.70 | 130.80 | -7.06% | -30.87% | 24/24 |
| 384,084 | 44 | 216.99 | 208.30 | -3.85% | 190.62 | 181.74 | -4.71% | -12.75% | 24/24 |
| 1,536,277 | 3 | 729.31 | 675.89 | -6.88% | 1,710.21 | 426.14 | -74.94% | -36.51% | 24/24 |
| 1,536,277 | 44 | 1,773.36 | 740.94 | -58.23% | 652.95 | 602.59 | -7.77% | -18.54% | 24/24 |

With the connection order reversed on both CPUs, the same 24 orders gave

| Bytes | CPU | Old socket | New socket | Change | Old negotiated | New negotiated | Change | New vs socket | Wins |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 6,020 | 3 | 29.05 | 28.77 | -0.69% | 29.31 | 28.80 | -1.79% | +0.24% | 9/24 |
| 6,020 | 44 | 34.19 | 33.77 | -1.51% | 33.79 | 33.72 | -0.04% | +0.09% | 12/24 |
| 96,036 | 3 | 66.53 | 63.23 | -4.43% | 54.30 | 50.84 | -6.03% | -19.03% | 22/24 |
| 96,036 | 44 | 77.76 | 73.21 | -5.88% | 67.29 | 64.50 | -4.32% | -11.84% | 24/24 |
| 384,084 | 3 | 193.25 | 186.38 | -3.52% | 146.35 | 137.41 | -6.11% | -26.17% | 24/24 |
| 384,084 | 44 | 223.98 | 210.61 | -6.12% | 185.22 | 177.24 | -4.23% | -15.46% | 24/24 |
| 1,536,277 | 3 | 1,876.24 | 682.07 | -63.83% | 520.81 | 470.39 | -9.80% | -31.15% | 24/24 |
| 1,536,277 | 44 | 802.83 | 757.01 | -5.97% | 1,847.69 | 609.46 | -66.87% | -19.39% | 24/24 |

The mapping won 286/288 eligible pairs on the new release. At 1,536,277
bytes it reduced elapsed time by 18.54–36.51% in all four comparisons.
Receiving the payload after its header took 0.32–0.38 µs to create
a view versus 203–297 µs for the socket body, before checksumming.
The server has to complete its copy before announcing a mapped result,
so this component alone overstates the end-to-end benefit.

The old server's second connection incurred a median 630–715 process
minor faults per largest response, whichever transport connected
second. The first incurred zero. The wait through receipt of the header
rose above 1 ms on the affected connection. Both new connections had
median zero minor faults in both orders. The 58–75% changes against
those slow samples include this effect. On the previously fault-free
connection, the new build reduced elapsed time by 6–10%. This experiment
does not establish the allocator mechanism or a universal crossover.
The ordinary pipe client can still use splice.

## Binding write constraints by table, 2026-12-27

The optimized C NewOrder code resolves a stock row and changes its
quantity, year-to-date quantity and order count by physical slot.
Prepared SQL already binds assignment locations, but the old UPDATE
loop still rediscovered which columns required validation. On each
dataset STOCK has 17 columns and 1,000 matching updates. The baseline
submitted 17,000 column positions for key discovery, 17,000 for CHECK
eligibility and 17,000 for required flags. This schema has no such
constraints.

M39ac2e binds required columns, key definitions and column checks once
per written table group. An UPDATE still proves an unassigned key
against the current data or validates it against staged values. SQL
CHECK expressions and foreign references run on live candidates.
The C reference does not implement SQL constraints or undo.

The comparison used identical Clang binaries built with native tuning,
-O3, full LTO and profile feedback. It kept both the scan and indexed C
implementations. Each frozen input has 600 requests and 4,851 or 4,852
SQL statements. Each of 15 rounds rotated the four executables. All
720 processes checked their results. SQL execution starts after parsing,
binding and native code publication. It includes worker launch, live
probes, staging, undo and reply formatting. No durable commits occur
inside the timed replay.

Rates are median requests per second. Change is the median of the 15
paired throughput differences in percent. Preparation and execution are
separate medians in milliseconds for the new build. The CPU column is
the first of the contiguous CPUs allocated to the workers.

| Seed | Workers | CPU | f2c27d8 | New SQL | Paired change | Wins | Prepare ms | Execute ms | C scan | C indexed | C / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 217,143 | 230,228 | +5.93% | 11/15 | 23.452 | 2.606 | 223,746 | 1,161,647 | 5.05× |
| A | 1 | 44 | 221,436 | 233,483 | +5.54% | 15/15 | 23.066 | 2.570 | 225,613 | 1,193,598 | 5.11× |
| A | 2 | 2 | 318,824 | 329,548 | +3.95% | 13/15 | 16.952 | 1.821 | 293,630 | 969,465 | 2.94× |
| A | 2 | 44 | 318,209 | 331,788 | +4.29% | 15/15 | 16.586 | 1.808 | 312,712 | 1,035,141 | 3.12× |
| A | 4 | 2 | 503,577 | 527,124 | +4.68% | 9/15 | 12.501 | 1.138 | 269,650 | 728,237 | 1.38× |
| A | 4 | 44 | 533,639 | 568,996 | +5.78% | 15/15 | 11.691 | 1.054 | 317,180 | 942,904 | 1.66× |
| B | 1 | 2 | 217,790 | 230,243 | +5.38% | 12/15 | 23.470 | 2.606 | 216,693 | 1,168,149 | 5.07× |
| B | 1 | 44 | 221,186 | 231,454 | +5.06% | 14/15 | 23.260 | 2.592 | 218,230 | 1,194,218 | 5.16× |
| B | 2 | 2 | 317,482 | 330,110 | +4.03% | 13/15 | 18.321 | 1.818 | 271,622 | 1,009,950 | 3.06× |
| B | 2 | 44 | 317,868 | 326,247 | +2.39% | 13/15 | 16.659 | 1.839 | 286,101 | 1,004,325 | 3.08× |
| B | 4 | 2 | 465,833 | 525,469 | +4.77% | 11/15 | 13.506 | 1.142 | 271,253 | 703,198 | 1.34× |
| B | 4 | 44 | 552,445 | 580,210 | +4.18% | 15/15 | 11.735 | 1.034 | 331,625 | 915,656 | 1.58× |

Prepared SQL won 156 of 180 pairs with median throughput up 4.95%.
Median paired preparation elapsed time rose 0.74%. Four workers on
CPUs 44–47 won all 30 pairs and reached 568,996 and 580,210 requests/s.
Indexed C remained 1.66 and 1.58 times as fast. On CPUs 2–5 SQL won
9 and 11 of 15 pairs. The separate medians there are noisier.
Four-worker C preparation on CPUs 44–47 was 27.29 and 26.72 µs.

The preceding and new releases matched the live constraint checks,
successful and failing set writes and 96 mixed batches with rollback
across one, two and four workers. The batches included 72 rejected
writes and 24 successes. Both releases restored the starting image.

Both frozen inputs saved 100 execution allocations. One-worker runs
fell from 1,856 to 1,756 and four-worker runs from 1,885 to 1,785.
Reallocations held at 50 per batch. The separate syscall trace counted
24 munmaps for one worker and 97 total calls including three thread
starts for four. There were no per-row syscalls or executable mappings.

The separate durable controls committed 400 transactions and verified
200 reads for each of two inputs at one, two and four clients. All six
runs had zero conflicts. Each recovered nine tables at generation 402.
Four-client throughput was 45.67 and 46.22 requests/s with p99 157.3
and 157.2 ms. These elapsed times include durable publication.

### STOCK diagnostic

Two phase markers in the diagnostic driver isolated one schema bind
during the initial bulk insert and one during batch preparation. No
STOCK binding occurred during execution. Counters confirmed 1,000
UPDATEs and 1,000 hits on both builds. None of the three full-schema
walks ran during execution on the new build. The required-slot list
was empty for STOCK. Constrained fixtures still visit actual required
slots.

Median elapsed time for the STOCK table group, in µs across 11 separate
diagnostic processes per build and placement, with detailed timers off

| Seed | CPUs | Before | After |
|---|---|---:|---:|
| A | 2–5 | 1,008.7 | 812.6 |
| A | 44–47 | 943.4 | 825.5 |
| B | 2–5 | 1,007.9 | 812.3 |
| B | 44–47 | 932.7 | 814.2 |

These are separate builds and time windows. Use the paired release
results above for attribution. STOCK, and the combined ORDERS,
CUSTOMER and HISTORY group, are now close on CPUs 44–47. The detailed
timers still show substantial work in staging and publishing updates.

### MERGE binding control (2026-12-27)

Repeated the preceding two-seed comparison against 71e22a2 after
changing destination binding in MERGE. The warehouse trace has no
MERGE. Treat this as a regression control. All 720 runs agreed with
the fixture. Across 180 paired measurements the median change in
prepared throughput was −0.38%, with 69 wins. On CPUs 44–47 the
four-worker medians in requests/s were as follows.

| Seed | Before | Current | Scanning C | Indexed C | Indexed C / current SQL |
|---|---:|---:|---:|---:|---:|
| A | 583,353 | 577,714 | 319,627 | 926,697 | 1.60× |
| B | 580,976 | 565,163 | 359,300 | 902,793 | 1.60× |

Preparation took 11.815 and 11.816 ms. The respective execution times
were 1.039 and 1.062 ms for 600 requests. The mixed trace runs in RAM
and excludes durable commit costs. It is an adapted workload.

The separate six durable recovery controls each recovered generation
402 and all nine tables after 400 commits and 200 reads. With 1, 2 and
4 clients, seed A delivered 45.77, 45.16 and 44.54 requests/s. Seed B
delivered 46.68, 45.96 and 46.41. No conflict retries occurred.

## Quoted projections and local clients, 2026-12-27

Repeated the [single-query transport comparison](#single-query-projection-and-mapped-replies-2026-12-27)
on the I23 release. Two real HA server processes ran on CPU 2, one
on fdad8f6 and one on I23. A separate local client used CPU 3 or 44,
with the socket and mapped connections opened in both orders. At each
size and placement the experiment used all 24 permutations of the
four combinations of binary and transport. Each trial repeated the SQL
256, 128, 48 or 24 times from smallest to largest. It checked the full
bytes during warmup and a CRC on every measured reply. The client used
a reusable socket buffer or a view into a 2 MiB read-only mapping.

The following compares the two transports on I23. Timings in µs
include the query, client consumption and the mapped acknowledgement.
Each percentage is the median of 96 paired changes. The elapsed
columns are separate medians, so their ratio can differ.

| Reply bytes | Socket µs | Negotiated µs | Change | Negotiated wins |
|---:|---:|---:|---:|---:|
| 6,020 | 32.57 | 31.45 | −0.57% | 58/96 |
| 96,036 | 70.68 | 61.59 | −14.83% | 95/96 |
| 384,084 | 207.56 | 178.80 | −21.47% | 93/96 |
| 1,536,277 | 719.28 | 551.23 | −28.98% | 96/96 |

The 6,020-byte control always went over the socket. Mapped delivery
won 284/288 eligible comparisons. The largest reply used 0.32 µs to
obtain the view after the header, versus 272.21 µs to receive the
socket body. That comparison alone excludes the server copy and the
acknowledgement. The paired elapsed measurements include both.
These figures concern clients consuming data in place. Output to a
pipe follows a different path.

A separate 512 KiB slot test checked every byte of a 192,852-byte
projection containing 64 UTF-8 values from "cost.v" beside V. It checked
descriptor seals and rejected writes, resize and writable mapping.
Four deliveries on the original session and four on a new session
after SIGKILL matched the ordinary stream. The uncommitted row was
absent and the original client still held its last reply.

### Prepared execution after column binding

The 720-process warehouse comparison used the same frozen seeds,
parameter streams and optimized Clang executables as the preceding
controls. SQL preparation ran before the execution timer. Each replay
verified results and all nine final tables. The median paired change
relative to fdad8f6 was +0.63%, with 121/180 wins. Treat this small
difference as a control for the binding change.

| Seed | CPUs | Workers | Prepare ms | Execute ms | SQL requests/s | Scan C | Indexed C |
|---|---|---:|---:|---:|---:|---:|---:|
| A | 44–47 | 4 | 11.839 | 1.041 | 576,387 | 315,305 | 926,601 |
| B | 44–47 | 4 | 11.857 | 1.038 | 577,844 | 337,261 | 924,851 |

Indexed C retained a 1.61× and 1.60× throughput advantage. These are
600-request runs of the adapted volatile trace, with neither durability
nor network service in the timed interval. No official TPC score is implied.

### Client receive system calls

Traced the release CLI separately with stdout redirected to regular
files. Four repeated SELECTs produced byte-identical 771,412-byte
output files, including four CLI line terminators. The ordinary client
made 100 recvfrom calls for 771,440 bytes including the headers. After
one descriptor exchange the mapped client used one read-only mmap and
four recvfrom calls for 32 header bytes. It received **zero** SQL
payload bytes via recvfrom. It still wrote the result to stdout and
acknowledged each use of the mapping. The syscall run was excluded
from the timings above.

## Direct staging of prepared updates, 2026-12-27

Each replay used 600 requests on frozen trace A or B (4,851 or 4,852
statements). Compared 912c62f and the new release with the same fully
optimized Clang scan and indexed implementations. All four programs
ran in rotating order, 15 rounds per seed, worker count and placement.
Each run checked reply values and all nine final tables. The CPU column
is the first logical CPU of a consecutive group sized to the worker
count. Rates are median requests/s for execution only. Each paired
change compares the two SQL rates in the same round. These volatile
runs exclude durable commits and IPC. They are not TPC-C scores.

| Seed | Workers | CPU | Prior SQL | SQL | Paired change | Wins | Prepare ms | Execute ms | Scan C | Indexed C | Indexed / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 178,859 | 194,496 | +9.77% | 12/15 | 29.830 | 3.085 | 189,179 | 927,427 | 4.77× |
| A | 1 | 44 | 232,356 | 256,852 | +10.04% | 14/15 | 22.479 | 2.336 | 222,587 | 1,202,265 | 4.68× |
| A | 2 | 2 | 267,368 | 264,324 | +0.29% | 8/15 | 21.381 | 2.270 | 234,745 | 814,406 | 3.08× |
| A | 2 | 44 | 322,558 | 326,329 | +2.63% | 12/15 | 16.302 | 1.839 | 298,892 | 1,039,651 | 3.19× |
| A | 4 | 2 | 245,231 | 291,571 | +10.57% | 10/15 | 19.201 | 2.058 | 228,376 | 599,845 | 2.06× |
| A | 4 | 44 | 571,841 | 588,249 | +2.25% | 10/15 | 11.557 | 1.020 | 325,011 | 983,476 | 1.67× |
| B | 1 | 2 | 186,600 | 216,939 | +14.74% | 13/15 | 24.910 | 2.766 | 198,265 | 991,044 | 4.57× |
| B | 1 | 44 | 230,468 | 253,333 | +10.92% | 15/15 | 22.763 | 2.368 | 218,253 | 1,193,664 | 4.71× |
| B | 2 | 2 | 212,837 | 244,459 | +9.66% | 12/15 | 20.882 | 2.454 | 243,209 | 735,181 | 3.01× |
| B | 2 | 44 | 321,302 | 318,548 | -1.33% | 6/15 | 16.323 | 1.884 | 304,575 | 1,061,864 | 3.33× |
| B | 4 | 2 | 273,150 | 320,315 | +3.40% | 8/15 | 16.932 | 1.873 | 245,813 | 663,662 | 2.07× |
| B | 4 | 44 | 562,801 | 585,540 | +3.35% | 12/15 | 11.705 | 1.025 | 328,909 | 881,865 | 1.51× |

The pooled median gain was 6.51% with 132 wins in 180 pairs. Placement
mattered. The four-worker gains on CPUs 44–47 were 2.25% and 3.35%.
The two-worker B case on CPUs 44–45 regressed 1.33% with six wins.
The indexed reference still led by 1.51–1.67× at four workers on 44–47.

The C stock loop writes three cells directly. Prepared SQL now stages
those cells in the partition journal and swaps them in place after
validation. The 64/256/1,024 point controls went from 5/7/9 reallocations
to zero. Requested bytes fell from 15,057/56,529/222,417 to
9,824/35,936/140,384. On A, one-worker execution fell from 1,756
allocations, 50 reallocations and 1,374,873 bytes to 1,745, 11 and
1,102,628. Four workers went from 1,785, 50 and 1,526,733 to 1,774,
10 and 1,254,924. The counters include allocation requests throughout
execution and do not measure resident memory.

### Shared memory across processes

Repeated the local socket and shared mapping comparison in both orders.
Each size has 96 paired observations across two placements. The 6,020
byte reply stayed on the socket with a median paired change of +0.74%.
The mapped client won 273 of 288 eligible pairs.

| Bytes | Socket µs | Negotiated µs | Paired latency change | Socket payload µs | Mapped access µs |
|---:|---:|---:|---:|---:|---:|
| 96,036 | 94.08 | 79.33 | −16.72% | 23.14 | 0.32 |
| 384,084 | 251.29 | 216.06 | −16.74% | 75.76 | 0.31 |
| 1,536,277 | 881.73 | 675.59 | −21.46% | 311.07 | 0.33 |

The client reads the shared mapping in place. The server still fills
it from the response buffer. Time to access a mapping excludes the
application's subsequent work to consume its contents.

### Independent commits and crash recovery

Each run used 400 separate committed writes and 200 reads over the
local service. All recovered generation 402 and matched every one
of the nine reference tables after SIGKILL. Publication remains the
main cost for this workload.

| Seed | Clients | Mixed requests/s | p50 ms | p95 ms | p99 ms |
|---|---:|---:|---:|---:|---:|
| A | 1 | 46.59 | 29.68 | 36.82 | 42.47 |
| A | 2 | 46.53 | 58.48 | 75.88 | 82.03 |
| A | 4 | 45.91 | 74.20 | 144.61 | 151.14 |
| B | 1 | 47.17 | 29.21 | 37.23 | 41.56 |
| B | 2 | 45.49 | 60.30 | 75.09 | 82.94 |
| B | 4 | 34.07 | 94.48 | 214.62 | 742.40 |

With four clients on seed B, the payment phase had p99 of 1,360 ms
and a maximum of 1,465 ms. No conflicts were reported. This one run
does not establish the source of the tail. Keep the durable path
separate from in-memory executor rates.

### Publication diagnostics

Separately instrumented the prior and current sources. In 11 runs per
seed and placement each STOCK group still performed 1,000 publications
and 3,000 swaps. Journal transfers fell from 120,000 bytes to zero
and growth events from 11 to zero. On CPUs 44–47 group medians went
from 827 to 715 µs on A and 822 to 705 µs on B. In the detailed
instrumentation, publication time fell from 189 to 115 µs and 190
to 113 µs respectively. Both still detached 1,000 version tokens.
These timers include probe overhead and were absent from the public
release comparison.

## Prepared writes and query scope, 2026-12-27

Repeated the direct-staging comparison using d1a72a2 as the SQL
baseline. The new release includes query-local derived tables and
upfront validation of named destinations. Both use the same frozen
warehouse data and fully optimized multithreaded Clang programs.
Each timed SQL run executes an already prepared batch once. The 600
requests exercise five transaction types grouped by phase, with no
durability or client transfer in the execution interval. This is a
workload derived from TPC-C, with no official tpmC interpretation.

| Seed | Workers | CPU | Prior SQL | SQL | Paired change | Wins | Prepare ms | Execute ms | Scan C | Indexed C | Indexed / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 255,715 | 259,480 | +1.09% | 14/15 | 22.827 | 2.312 | 234,261 | 1,178,067 | 4.54× |
| A | 1 | 44 | 257,090 | 259,076 | +1.02% | 13/15 | 22.803 | 2.316 | 223,516 | 1,177,926 | 4.55× |
| A | 2 | 2 | 323,311 | 336,304 | +3.86% | 13/15 | 16.727 | 1.784 | 286,767 | 1,035,835 | 3.08× |
| A | 2 | 44 | 326,749 | 338,764 | +3.88% | 15/15 | 16.414 | 1.771 | 301,539 | 1,026,037 | 3.03× |
| A | 4 | 2 | 471,395 | 516,470 | +7.60% | 10/15 | 12.768 | 1.162 | 266,753 | 707,146 | 1.37× |
| A | 4 | 44 | 601,083 | 635,374 | +6.80% | 15/15 | 11.680 | 0.944 | 297,919 | 959,490 | 1.51× |
| B | 1 | 2 | 254,120 | 263,424 | +3.41% | 13/15 | 23.133 | 2.278 | 224,525 | 1,192,826 | 4.53× |
| B | 1 | 44 | 257,003 | 265,891 | +3.48% | 15/15 | 22.741 | 2.257 | 230,732 | 1,186,563 | 4.46× |
| B | 2 | 2 | 322,710 | 334,378 | +3.17% | 13/15 | 16.855 | 1.794 | 310,687 | 945,597 | 2.83× |
| B | 2 | 44 | 326,100 | 336,034 | +2.97% | 14/15 | 16.561 | 1.786 | 326,175 | 1,062,558 | 3.16× |
| B | 4 | 2 | 525,014 | 530,084 | +3.08% | 11/15 | 12.999 | 1.132 | 263,907 | 688,013 | 1.30× |
| B | 4 | 44 | 598,523 | 622,463 | +4.25% | 14/15 | 11.719 | 0.964 | 350,800 | 925,161 | 1.49× |

All 720 runs passed the result and final-state checks. Across 180 pairs
the median SQL change was +3.21% with 160 wins. The changes include
both correctness fixes and the resulting release code layout. This
comparison cannot attribute the gain to one change. On CPUs 44–47
the four-worker gap to indexed C was 1.51× on A and 1.49× on B.
Execution still made 1,745 allocations and 11 reallocations with one
worker and 1,774 and 10 with four on each input. The separate point
controls retained zero reallocations at all three lengths.

### Local clients after write binding

Repeated the same 96 matched observations at each output size including
CRC of all bytes, in-place access and acknowledgement. The negotiated
client won 285 of 288 eligible pairs. The 6,020-byte control remained
on the stream and its paired latency changed by +0.32%. Whole-request
time includes the server copy, the header, client processing and ACK.
Access time excludes processing the bytes after obtaining the view.

| Bytes | Socket µs | Negotiated µs | Paired change | Wins | Socket payload µs | Mapped access µs |
|---:|---:|---:|---:|---:|---:|---:|
| 96,036 | 72.11 | 64.20 | −14.77% | 94/96 | 21.54 | 0.30 |
| 384,084 | 206.60 | 172.71 | −16.81% | 95/96 | 67.98 | 0.32 |
| 1,536,277 | 717.72 | 586.09 | −21.65% | 96/96 | 275.08 | 0.32 |

### Durable control after write binding

One run per seed and client count, each starting from a fresh service
with a standby. All six runs completed 400 independent write commits
and 200 reads with zero serialization conflicts. Each recovered
generation 402 after a kill and matched all nine final tables.

| Seed | Clients | Mixed requests/s | p50 ms | p95 ms | p99 ms |
|---|---:|---:|---:|---:|---:|
| A | 1 | 46.94 | 29.55 | 36.50 | 41.95 |
| A | 2 | 47.11 | 58.21 | 73.11 | 77.72 |
| A | 4 | 46.11 | 70.79 | 142.10 | 156.56 |
| B | 1 | 47.33 | 29.30 | 36.26 | 42.33 |
| B | 2 | 45.92 | 59.87 | 75.88 | 80.04 |
| B | 4 | 33.74 | 122.52 | 209.73 | 242.84 |

### Warehouse reply bytes after recovery

The release CLI ran the mixed write batch on an isolated service with
8 MiB shared slots. After generation 3 was acknowledged, the harness
killed the single primary, started member 1 and queried all nine
tables in a read-only batch over each transport. Both transports
matched the replay export byte for byte. The database stayed at
generation 3. The Linux client wrote to a regular file in each run.

| Seed | Batch | Payload bytes | Socket bytes after setup | Socket reads | Read-only mappings |
|---|---|---:|---:|---:|---:|
| A | Mapped writes and reads | 186,686 | 8 | 1 | 1 |
| A | Ordinary recovery query | 4,047,926 | 4,047,934 | 497 | 0 |
| A | Mapped recovery query | 4,047,926 | 8 | 1 | 1 |
| B | Mapped writes and reads | 187,329 | 8 | 1 | 1 |
| B | Ordinary recovery query | 4,048,076 | 4,048,084 | 497 | 0 |
| B | Mapped recovery query | 4,048,076 | 8 | 1 | 1 |

The payload excludes the CLI's trailing newline. Each mapped client
also received a one-byte handshake with a sealed descriptor and sent
an acknowledgement. The eight-byte header is the complete socket
receive traffic after setup for each mapped batch. The server still
copies finalized bytes into the mapping, and stdout still consumes
them. Read counts can vary with scheduling. The test sums successful
transfers and checks byte totals independently of syscall count.
Traces do not contribute to any throughput measurement.

### Reversed durable run order

Repeated the same independent commits with B before A on release
84f44f4. The table reports mixed requests/s. All six runs again
recovered generation 402 and all nine tables with zero conflicts.

| Seed | One client | Two clients | Four clients |
|---|---:|---:|---:|
| B | 33.58 | 33.94 | 46.23 |
| A | 46.53 | 45.47 | 41.66 |

The slower result moved to B at one and two clients. B at four
clients recovered to 46.23 requests/s. These observations do not establish
a repeatable four-client penalty on this seed alone. They do not
isolate the cause of the variation. See I27.

The separate stock analytical harness completed Q1, Q5, Q6, Q12 and
Q22 without engine errors. It used its own text execution path and
was excluded from the prepared SQL and C comparison.

## Worker storage for prepared UPDATE, 2026-12-27

The hand-written C loop advances through contiguous order inputs.
SQL now stores the bound SET expressions together per worker and
selects a range for each UPDATE. This removes one small allocation
and release per statement, apart from the worker's own vector.
All operands still belong to their original statements. No table
storage is exposed to a client.

### Prepared execution and optimized C

Both frozen workloads contain 600 mixed requests, expanded to 4,851
or 4,852 statements. Each case used 15 paired repetitions, rotating
the previous SQL release (84f44f4), this release, and both paths of
the optimized Clang C control on identical inputs. The CPU column
gives the first CPU of a consecutive set of the indicated width.
The controls use profile feedback, native tuning, -O3 and full LTO.
Every run checked reads and final state. Rates count requests per
second for resident execution of one batch, excluding preparation.
These are workload experiments, outside the audited TPC-C protocol.

The SQL timer covers execution of a previously compiled, single-use
plan through worker cleanup. Preparation includes parsing, binding
and native compilation. Paired changes use the median of individual
ratios, so they can differ in sign from a ratio of medians.

| Seed | Workers | CPU | Prior SQL | SQL | Paired change | Wins | Prepare ms | Execute ms | Scan C | Indexed C | Indexed / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 259,125 | 256,827 | -0.99% | 3/15 | 23.009 | 2.336 | 224,190 | 1,169,529 | 4.55× |
| A | 1 | 44 | 261,017 | 258,297 | -0.75% | 3/15 | 22.686 | 2.323 | 222,452 | 1,182,133 | 4.58× |
| A | 2 | 2 | 337,440 | 338,524 | +1.11% | 10/15 | 16.727 | 1.772 | 296,637 | 1,031,726 | 3.05× |
| A | 2 | 44 | 337,467 | 338,905 | +0.78% | 10/15 | 16.437 | 1.770 | 290,560 | 1,039,878 | 3.07× |
| A | 4 | 2 | 521,988 | 535,505 | +5.45% | 11/15 | 12.722 | 1.120 | 239,414 | 714,357 | 1.33× |
| A | 4 | 44 | 618,086 | 628,735 | +3.22% | 8/15 | 11.687 | 0.954 | 320,276 | 946,042 | 1.50× |
| B | 1 | 2 | 197,219 | 191,954 | -4.27% | 6/15 | 29.449 | 3.126 | 185,089 | 874,942 | 4.56× |
| B | 1 | 44 | 236,034 | 244,674 | +0.35% | 10/15 | 23.801 | 2.452 | 218,111 | 1,132,054 | 4.63× |
| B | 2 | 2 | 288,863 | 278,658 | -0.73% | 7/15 | 18.741 | 2.153 | 288,138 | 899,545 | 3.23× |
| B | 2 | 44 | 329,777 | 333,682 | +1.63% | 13/15 | 16.733 | 1.798 | 299,775 | 1,033,081 | 3.10× |
| B | 4 | 2 | 322,904 | 328,194 | +3.19% | 8/15 | 18.783 | 1.828 | 197,799 | 667,133 | 2.03× |
| B | 4 | 44 | 622,138 | 599,529 | +0.90% | 9/15 | 11.776 | 1.001 | 318,641 | 901,170 | 1.50× |

The median paired change was +0.33% with 98 wins in 180 pairs.
With one, two and four workers the changes were −0.67%, +1.11%
and +1.57% respectively. The allocation improvement is consistent.
A throughput improvement across all configurations is unproven.
Indexed C retained a 1.50× advantage on CPUs 44–47 on both seeds.

### Bound storage and release counts

The allocator meter includes destruction inside execution.
Each 64, 256 and 1,024 point UPDATE case now reports 12 allocations,
zero growth and 41 frees. Previous free counts were 104, 296 and
1,064. The four-worker mixed batch has three workers with UPDATE
assignments. Its execution allocation count stayed at 1,774 and
the one-worker count stayed at 1,745. This change targets preparation
allocations and execution frees. It does not remove expression work.

| Seed | Workers | Prior bind allocations | Bind allocations | Prior execute frees | Execute frees |
|---|---:|---:|---:|---:|---:|
| A | 1 | 9,386 | 7,587 | 5,963 | 4,164 |
| A | 4 | 9,423 | 7,626 | 6,001 | 4,204 |
| B | 1 | 9,390 | 7,591 | 5,967 | 4,168 |
| B | 4 | 9,427 | 7,630 | 6,005 | 4,208 |

A follow-up used 40 balanced one-worker pairs for each seed and
placement. The SQL binaries alternated order and checked every
result. Grouped assignments won only 27 of 160 pairs, with a −1.48%
median change. A changed by −0.79% and −0.45% on CPUs 2 and 44.
B changed by −2.21% and −2.56%. This confirms a one-worker penalty
in this run. See I28.

### Timing the last owner of the assignments

Separate diagnostic builds replayed each seed on both CPU sets
11 times for group timings and another 11 for operation counters.
The STOCK group used to drop 1,000 vectors containing 624,000 bytes
of SET storage. The worker now holds 3,000 slots in a single vector
of capacity 3,000. STOCK still published 1,000 changesets with 3,000
cell swaps, no copied undo payload and no undo growth. The following
medians are in microseconds on CPUs 44–47.

| Seed | Version | STOCK group | Per-statement drops summed | Worker cleanup | Whole worker with cleanup |
|---|---|---:|---:|---:|---:|
| A | Prior | 690.8 | 125.1 | 0.6 | 1,071.1 |
| A | Grouped | 634.6 | 43.9 | 45.2 | 1,115.3 |
| B | Prior | 685.0 | 126.4 | 0.6 | 1,070.4 |
| B | Grouped | 621.9 | 44.5 | 44.8 | 1,109.4 |

Per-statement drops include predicates and previously also included
the assignment vectors. Grouping moves expression destruction to
worker exit. The last column includes other work on the same worker
and diagnostic logging. It increased on this placement despite
the lower STOCK time. On CPUs 2–5 it fell from 1,235.5 to 1,193.4 µs
on A and from 1,432.4 to 1,121.4 µs on B. These diagnostic samples
were taken in separate blocks and carry instrumentation overhead.
Use the interleaved release runs above to judge throughput.

### Shared reply slot and client copies

The local reader consumed all bytes by CRC32 and checked warmup
contents against the expected UTF-8 result. The socket baseline
already reuses its receive buffer. The negotiated reader takes a
view of a read-only 2 MiB mapping and acknowledges it after use.
Each size has 96 paired samples across two CPU placements and both
run orders. Whole-request times include SQL, transfer, checking
and the mapped acknowledgement. Access time measures obtaining
a view after reading the header and excludes CRC32.

| Bytes | Socket µs | Negotiated µs | Paired change | Wins | Socket access µs | Negotiated access µs |
|---:|---:|---:|---:|---:|---:|---:|
| 6,020 | 34.15 | 34.67 | +0.79% | 41/96 | 5.29 | 5.47 |
| 96,036 | 75.56 | 66.60 | −12.01% | 90/96 | 21.75 | 0.34 |
| 384,084 | 233.31 | 192.53 | −18.52% | 87/96 | 72.41 | 0.31 |
| 1,536,277 | 816.69 | 661.96 | −21.32% | 93/96 | 302.59 | 0.35 |

The 6,020-byte case uses the socket in both modes. Eligible replies
won 270 of 288 comparisons. Only the header travels over the socket
after setup for each mapped reply. The client avoids a receive
buffer copy. The server still copies finalized output to the shared
slot. A client can inspect that memory before the header arrives,
so writing a speculative result directly into it could expose a
failed statement. CLI output to a pipe or file has separate costs.

The post-crash CLI checks used 8 MiB slots and compared every output
byte. The 4,047,926 and 4,048,076 byte recovery queries used eight
socket bytes each after setup. Ordinary clients read the payload plus
eight bytes. The CLI output files and all nine recovered tables matched.

### Independent commits after grouping UPDATE assignments

One run per seed and client count, each starting from a fresh service
with a standby. All six runs completed 400 independent write commits
and 200 reads with zero serialization conflicts. Each recovered
generation 402 after a kill and matched all nine final tables.

| Seed | Clients | Mixed requests/s | p50 ms | p95 ms | p99 ms |
|---|---:|---:|---:|---:|---:|
| A | 1 | 46.26 | 29.59 | 37.71 | 42.31 |
| A | 2 | 46.80 | 58.87 | 73.67 | 81.99 |
| A | 4 | 45.55 | 71.93 | 149.22 | 161.22 |
| B | 1 | 46.38 | 30.01 | 37.35 | 43.25 |
| B | 2 | 45.69 | 60.51 | 74.41 | 79.77 |
| B | 4 | 45.89 | 92.80 | 145.11 | 156.13 |

The latest six runs span 45.55 to 46.80 requests/s. Earlier runs
varied more widely. I27 remains open. The host container ran on
physical node 0. Two containers on separate virtual NUMA nodes
passed promotion, rejoin and failback. Dedicated guest reset tests
covered open, staged and acknowledged writes. The host lacks a second
physical NUMA node for a hardware locality comparison.

### Releasing operands after each UPDATE

I28 follow-up. Two isolated builds used the same Rust compiler,
optimization level 2, one code generation unit and the same replay
driver. The control retained the vector until worker exit. The
experiment consumed a Vec::IntoIter in statement order, lending each
prefix to the update and releasing it immediately afterwards. Both
used the same number of backing vectors. Each worker count covered
24 pairs on each seed and CPU placement with balanced execution
order, yielding 384 verified executions across the two configurations.

| Workers | Earlier release wins | Paired throughput change |
|---:|---:|---:|
| 1 | 35/96 | −0.62% |
| 4 | 41/96 | −0.74% |

The experiment did not recover the single-worker loss. Iterator
advancement and drop timing changed together. This comparison cannot
isolate either cost. The release implementation remains unchanged.

## Compact prepared expressions, 2026-12-27

Each frozen seed binds 4,100 SET operands to 13 distinct shared
programs. The enum still reserves room for the largest variant at
every site. A local expression used to retain the source instructions
even after emitting a self-contained typed executable. The two now
occupy the same space at different times. Numeric execution and
the typed exit both remain available.

### Allocation bytes during binding

The table shows cumulative bytes requested from the allocator during
binding, excluding parsing. The allocator call counts stayed constant.
These totals include other plan storage and vector growth. They do
not measure peak resident memory. The dedicated 64, 256 and 1,024
point-update batches still allocate 12 times, never grow their
vectors and free 41 allocations during execution.

| Seed | Workers | Prior bytes | Bytes | Saved | Reduction | Allocations |
|---|---:|---:|---:|---:|---:|---:|
| A | 1 | 7,813,259 | 7,158,059 | 655,200 | 8.39% | 7,587 |
| A | 4 | 7,627,727 | 6,993,807 | 633,920 | 8.31% | 7,626 |
| B | 1 | 7,813,515 | 7,158,315 | 655,200 | 8.39% | 7,591 |
| B | 4 | 7,627,983 | 6,994,063 | 633,920 | 8.31% | 7,630 |

### Prepared comparison against Clang

The same two verified traces each represent 600 mixed requests.
The previous release used worker storage from 360d349. Both SQL
executables parse and compile a single-use plan before timing
execute_into, including cleanup. The C executable uses LLVM Clang,
-O3, native tuning, full LTO and profile feedback on the same data.
The CPU column specifies the first CPU in a consecutive set.
The rates count resident requests/s. This is a local workload
comparison outside the official TPC-C protocol.

There were 720 checked replays across four implementations, two
traces, three worker counts and two CPU placements. All SQL results,
C reads and final tables matched the controls. The median of paired
changes was +0.37% with 105 wins in 180 pairs. Individual column
medians need not have the same ordering as the paired changes.
For example, seed A on CPU 2 had a considerably lower single-worker
median rate despite the paired change being close to zero.

| Seed | Workers | CPU | Prior SQL | SQL | Paired change | Wins | Prepare ms | Execute ms | Scan C | Indexed C | Indexed / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 240,615 | 215,722 | +0.03% | 8/15 | 23.956 | 2.781 | 212,776 | 1,075,203 | 4.98× |
| A | 1 | 44 | 259,102 | 259,168 | +0.03% | 9/15 | 22.324 | 2.315 | 216,927 | 1,188,211 | 4.58× |
| A | 2 | 2 | 337,262 | 332,740 | -0.77% | 5/15 | 16.675 | 1.803 | 288,605 | 954,352 | 2.87× |
| A | 2 | 44 | 341,030 | 340,790 | +0.07% | 8/15 | 16.166 | 1.761 | 279,786 | 1,022,653 | 3.00× |
| A | 4 | 2 | 527,766 | 542,344 | +6.17% | 9/15 | 12.565 | 1.106 | 275,513 | 708,894 | 1.31× |
| A | 4 | 44 | 627,431 | 638,823 | +1.82% | 8/15 | 11.323 | 0.939 | 313,115 | 937,984 | 1.47× |
| B | 1 | 2 | 251,349 | 252,030 | +0.50% | 9/15 | 23.062 | 2.381 | 229,994 | 1,172,851 | 4.65× |
| B | 1 | 44 | 252,526 | 256,446 | +2.03% | 12/15 | 22.446 | 2.340 | 229,460 | 1,182,089 | 4.61× |
| B | 2 | 2 | 336,530 | 336,553 | +0.89% | 10/15 | 16.386 | 1.783 | 315,559 | 1,056,147 | 3.14× |
| B | 2 | 44 | 336,583 | 340,012 | +1.02% | 12/15 | 16.191 | 1.765 | 303,733 | 1,047,446 | 3.08× |
| B | 4 | 2 | 546,028 | 551,195 | -2.28% | 7/15 | 12.309 | 1.089 | 271,251 | 737,286 | 1.34× |
| B | 4 | 44 | 600,551 | 610,899 | +0.34% | 8/15 | 11.516 | 0.982 | 333,327 | 939,808 | 1.54× |

### Three layouts in balanced order

An independent control included the pre-grouping SQL binary
(84f44f4), worker-grouped assignments (360d349) and the new compact
layout. Each cell has 24 comparisons covering all six execution
orders four times, for 576 verified SQL executions. Each change
below is the compact version relative to the named control.

| Seed | Workers | CPU | Versus original | Wins | Versus grouped | Wins |
|---|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | -0.19% | 10/24 | +0.25% | 15/24 |
| A | 4 | 2 | +2.14% | 15/24 | -2.32% | 8/24 |
| A | 1 | 44 | +0.24% | 14/24 | +0.36% | 17/24 |
| A | 4 | 44 | -0.29% | 12/24 | -1.25% | 11/24 |
| B | 1 | 2 | -2.36% | 5/24 | +1.12% | 20/24 |
| B | 4 | 2 | +0.15% | 12/24 | -1.34% | 9/24 |
| B | 1 | 44 | -2.61% | 1/24 | +0.93% | 20/24 |
| B | 4 | 44 | -3.18% | 6/24 | -0.35% | 11/24 |

The compact version gained 0.80% over grouped storage with one
worker, winning 72 of 96 pairs. It remained 1.30% behind the
original, winning 30 of 96. On B the residual loss appeared on
both CPUs. Four workers lost 1.19% against grouped storage in this
control after gaining 1.28% in the interleaved C comparison. Against
the original, four workers lost 0.86% in the balanced control.
I28 remains open. The consistent benefit here is lower binding
memory, with no demonstrated overall throughput improvement.

### Single-worker profile

The SET entry, including its destination, fell from 208 to 168 bytes
on x86-64. The 4,100-element assignment vector shrank from 852,800
to 688,800 bytes. Numeric frame, typed program and inline arguments
kept their representations. Counts below are dynamic executions,
so the same prepared expression can contribute more than once.

These are independent diagnostic builds with 11 samples per case
on CPU 44. Each build also ran the same checks on CPU 2. Each replay
verified the results. Times in µs are medians of per-replay totals.
Timers for argument access, numeric kernel entry, the UPDATE probe
and all first-use index builds overlap other operations and include
instrumentation costs. The ORDER_LINE subset belongs to the index
build total. Worker binding cleanup ran separately without inner timers.

| Seed | Layout | Shared calls | Numeric calls | Inline calls | Literals | Argument µs | Numeric µs | UPDATE probe µs | Index µs | ORDER_LINE µs | Cleanup µs |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | Grouped | 9,220 | 8,620 | 8,000 | 14,060 | 231.1 | 379.6 | 133.5 | 466.3 | 274.8 | 111.2 |
| A | Compact | 9,220 | 8,620 | 8,000 | 14,060 | 230.6 | 392.7 | 143.4 | 506.9 | 298.8 | 129.1 |
| B | Grouped | 9,224 | 8,624 | 8,000 | 14,072 | 231.1 | 374.3 | 130.1 | 463.9 | 274.0 | 113.1 |
| B | Compact | 9,224 | 8,624 | 8,000 | 14,072 | 230.5 | 387.7 | 139.5 | 500.3 | 298.1 | 131.8 |

Both exports contain 11,000 ORDER_LINE rows in 2,200 disjoint runs
of five. C can locate a line group by position. SQL checks every key,
counts bucket occupancy and scatters an individual position for each
line. A general optimization must also preserve interleaved duplicates,
gaps, ordering, mutation visibility and fallback for sparse keys.

### Warmed controls at 1,024 rows

Two separate 24-pair controls reversed binary order across CPUs 2
and 44. The values below are paired time changes, so negative values
mean less elapsed time. All outputs matched.

| Operation | First order | Reversed order |
|---|---:|---:|
| Point updates | −3.06% | −2.82% |
| First projection | +4.90% | +4.68% |
| Reused projection | +6.14% | +5.14% |
| Ordered first row | +1.03% | +0.74% |
| Full-table update | +2.06% | +0.89% |

The released cost-probe binary now checks the shared binding tag
twice in with_inputs before numeric dispatch. Repeating a scan
amplifies this cost. The comparison alone cannot establish how
much of the change comes from the second test.

### Client timing after compacting expressions

The server ran on CPU 2 and the client on CPU 3 or 44. The reader
used a preallocated socket buffer or consumed a read-only 2 MiB
mapping in place. In both orders it verified the UTF-8 response
with CRC32, checking every warmup byte. There were 96 pairs per
size. Each request time includes client processing and any required
acknowledgement. Payload access excludes checking the content.

| Bytes | Socket µs | Negotiated µs | Paired change | Wins | Socket payload µs | Negotiated access µs |
|---:|---:|---:|---:|---:|---:|---:|
| 6,020 | 33.12 | 31.99 | −0.23% | 52/96 | 4.72 | 4.61 |
| 96,036 | 72.63 | 61.25 | −13.35% | 96/96 | 18.77 | 0.30 |
| 384,084 | 205.32 | 173.13 | −17.55% | 95/96 | 67.56 | 0.30 |
| 1,536,277 | 721.01 | 544.50 | −25.53% | 96/96 | 272.84 | 0.32 |

The smallest reply stayed on the socket. Mapped reads won 287 of
288 eligible pairs. The shared slot still receives a server-side
copy of finalized output. These results compare two transports
on the same release. They do not attribute the latency difference
to the expression layout.

With 8 MiB slots the post-crash clients verified 4,047,926 and
4,048,076 bytes of results over each transport. The mapped clients
received eight socket bytes per batch after setup and used one
read-only mapping each. The ordinary clients received the same
payload plus eight bytes. These checks used separate traced runs.

### Independent commits after compacting expressions

One run per seed and client count, each starting from a fresh service
with a standby. All six runs completed 400 independent write commits
and 200 reads with zero serialization conflicts. Each recovered
generation 402 after a kill and matched all nine final tables.

| Seed | Clients | Mixed requests/s | p50 ms | p95 ms | p99 ms |
|---|---:|---:|---:|---:|---:|
| A | 1 | 45.57 | 30.27 | 37.97 | 42.38 |
| A | 2 | 44.02 | 61.29 | 78.03 | 89.14 |
| A | 4 | 44.98 | 73.94 | 148.67 | 157.45 |
| B | 1 | 45.26 | 29.82 | 39.20 | 48.09 |
| B | 2 | 31.71 | 85.78 | 109.96 | 127.32 |
| B | 4 | 29.01 | 133.98 | 216.40 | 690.51 |

In a separate B run we traced fsync and rename across the service
processes. Each case had 402 publications. We excluded the first
two for initialization, leaving 400 measured commits and 4,610
successful fsync calls per case. Replica time is the union of sync
intervals within each commit, including replica directories, so
parallel calls count once. Manifest and root directory synchronization
follow serially. These times include tracing and cannot be used to
rank the resident execution paths.

| Clients | Replica s | CURRENT.next s | Root s | Total wall s | In fsync |
|---:|---:|---:|---:|---:|---:|
| 1 | 5.037 | 2.606 | 2.566 | 13.218 | 77.2% |
| 2 | 5.049 | 2.585 | 2.561 | 13.464 | 75.7% |
| 4 | 5.233 | 2.665 | 2.660 | 14.095 | 74.9% |

The traced B runs recovered the same generation and tables with
zero conflicts. They reached 45.39, 44.56 and 42.57 requests/s.
The slow two- and four-client untraced cases did not recur here.
Their NewOrder, Payment and Delivery phases took longer. The read
phases together used less than 20 ms in each of those untraced
cases. The sync share identifies a cost to investigate and does
not establish the cause of the variation in I27. No durability
barrier was removed.

## Dispatching before schema binding, 2026-12-28

**Rejected experiment.** The tested change moved schema binding
inside the local expression branch. Inspection of the release row
driver confirmed that the shared path went from two comparisons
of the binding tag to one. The production source retains 74fc78a.

The isolated Rust builds gained 0.27% and 0.68% with one and four
workers on 192 pairs. Reused projection time fell 3.20% over 24
pairs. The linked release reversed the result. The same 720-run
prepared comparison against the retained SQL and both Clang
controls yielded 59 wins in 180 SQL pairs. Median request throughput
fell 0.64%. Both controls and all result comparisons passed.

| Workers | Paired change | Wins | Separate three-layout change against 74fc78a | Wins |
|---:|---:|---:|---:|---:|
| 1 | −0.94% | 12/60 | −1.03% | 28/96 |
| 2 | −0.53% | 19/60 | — | — |
| 4 | −0.12% | 28/60 | −0.79% | 41/96 |

The three-layout run checked another 576 executions, covering all
six relative orders four times for each combination of seed, CPU
placement and worker count. At 1,024 rows, two independent release
controls measured elapsed time changes of +2.41% and +0.33% for
first projection and +2.37% and +0.06% for reused projection.
Full-table UPDATE took 1.02% and 0.53% less time. The evidence
does not support adopting this change for the mixed workload.

A final 48-pair check measured the row controls together. Every
order of the three builds ran four times on each CPU. The first
three numeric columns are median elapsed microseconds for a complete
fixture at 1,024 rows. Changes are paired trial times relative to
each named build. Wins count shorter trial times.

| Operation | Grouped | Compact | Trial | vs grouped | Wins | vs compact | Wins |
|---|---:|---:|---:|---:|---:|---:|---:|
| prepared_points | 278.57 | 267.39 | 269.00 | -3.26% | 41/48 | +0.26% | 23/48 |
| prepared_replies | 1,865.77 | 1,894.84 | 1,891.82 | +1.32% | 3/48 | -0.16% | 27/48 |
| prepared_dense | 16.52 | 16.73 | 16.68 | +0.94% | 17/48 | -0.94% | 31/48 |
| prepared_groups | 24.68 | 24.94 | 24.91 | +0.79% | 18/48 | -0.02% | 24/48 |
| prepared_project | 757.09 | 787.64 | 792.78 | +4.11% | 5/48 | +0.42% | 17/48 |
| prepared_reuse | 731.44 | 770.09 | 776.09 | +6.44% | 4/48 | +1.01% | 19/48 |
| prepared_first | 491.52 | 495.27 | 493.60 | +0.61% | 18/48 | -0.14% | 28/48 |
| prepared_update | 674.01 | 680.40 | 679.99 | +0.96% | 13/48 | -0.31% | 27/48 |

The trial also passed both standard test profiles, mapped and
ordinary recovery, all six independent-commit cases, virtual and
physical placement checks and guest resets. The analytical harness
completed its five queries. These checks establish coverage for
the experiment. The performance conclusions use the prepared probes
and replays only. The retained product is the compact build.

## Consecutive pair indexes, 2026-12-28

The C reference can derive an order's first line from its position.
Both exports have 2,200 adjacent groups of five rows in ORDER_LINE.
SQL checks the current version and records the start and exclusive
end for each group. Widths may vary, keys can arrive in any order
and empty cells are legal. A key split across runs still needs the
stable scatter. The native loops keep the same residual checks.

### Allocation during prepared execution

Each execution avoided one allocation, one free and 88,008 bytes.
That is 11,000 eight-byte positions and one directory sentinel.
The range directory uses the same eight bytes per cell as the old
starting offsets. Cumulative bytes requested include scratch and
output. They do not measure the peak resident set.

| Seed | Workers | Prior bytes | Bytes | Saved | Reduction |
|---|---:|---:|---:|---:|---:|
| A | 1 | 1,102,628 | 1,014,620 | 88,008 | 7.98% |
| A | 4 | 1,254,924 | 1,166,916 | 88,008 | 7.01% |
| B | 1 | 1,101,884 | 1,013,876 | 88,008 | 7.99% |
| B | 4 | 1,254,260 | 1,166,252 | 88,008 | 7.02% |

### Prepared SQL and the C reference

Each seed contains 600 adapted warehouse requests. Use the
[Clang harness](tests/benchmark/tpcc/reference.sh) and the same
[frozen trace replay](tests/benchmark/tpcc/replay.rs) as the prior
release. Clang uses -O3, native tuning, full LTO and profile feedback.
SQL parses and compiles the single-use batch before timing execution.
The execute interval includes initial indexing, results and cleanup.
These are resident requests/s outside the official TPC-C protocol.
Durable client commits are measured separately.

Across 720 runs, both SQL executables verified every reply and table,
and both C modes matched the read and final-state controls. Rates
and times below are medians. CPU is the first of consecutive logical
CPUs. The change column compares each pair to 74fc78a before taking
the median. SQL won 151 of 180 comparisons with a median gain of
3.27%. The one, two and four worker gains were 2.17%, 6.05% and
2.34% with 56, 58 and 37 wins out of 60 respectively.

| Seed | Workers | CPU | Prior SQL | SQL | Paired change | Wins | Prepare ms | Execute ms | Scan C | Indexed C | Indexed / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 258,888 | 263,101 | +1.59% | 15/15 | 22.698 | 2.280 | 224,295 | 1,188,721 | 4.52× |
| A | 1 | 44 | 260,233 | 264,957 | +1.71% | 11/15 | 22.661 | 2.265 | 229,755 | 1,178,754 | 4.45× |
| A | 2 | 2 | 341,801 | 360,598 | +5.05% | 13/15 | 16.646 | 1.664 | 319,492 | 1,020,538 | 2.83× |
| A | 2 | 44 | 339,732 | 358,288 | +5.93% | 15/15 | 16.391 | 1.675 | 315,900 | 1,031,525 | 2.88× |
| A | 4 | 2 | 562,827 | 568,555 | +0.31% | 8/15 | 12.043 | 1.055 | 282,374 | 732,098 | 1.29× |
| A | 4 | 44 | 639,297 | 648,828 | +1.93% | 9/15 | 11.486 | 0.925 | 313,391 | 938,095 | 1.45× |
| B | 1 | 2 | 259,481 | 267,000 | +3.03% | 15/15 | 22.720 | 2.247 | 222,954 | 1,194,056 | 4.47× |
| B | 1 | 44 | 261,290 | 268,392 | +2.73% | 15/15 | 22.564 | 2.236 | 228,775 | 1,184,982 | 4.42× |
| B | 2 | 2 | 339,664 | 363,673 | +6.52% | 15/15 | 16.490 | 1.650 | 330,905 | 1,052,004 | 2.89× |
| B | 2 | 44 | 340,006 | 361,685 | +6.19% | 15/15 | 16.325 | 1.659 | 336,801 | 1,033,270 | 2.86× |
| B | 4 | 2 | 558,924 | 567,032 | +2.27% | 9/15 | 12.131 | 1.058 | 271,324 | 715,429 | 1.26× |
| B | 4 | 44 | 625,966 | 647,908 | +3.78% | 11/15 | 11.551 | 0.926 | 355,406 | 950,799 | 1.47× |

A separate 576-run experiment rotated all six execution orders four
times per cell. At one worker the new release beat 84f44f4 by 1.47%
(82/96) and 74fc78a by 2.58% (89/96). At four workers those differences
were 1.49% (60/96) and 0.94% (52/96). Four-worker improvements vary
by placement. Seed B on CPUs 44–47 lost 0.22% against 74fc78a here.
The one-worker regression tracked in I28 did not recur in this sample.

| Seed | Workers | CPU | vs 84f44f4 | Wins | vs 74fc78a | Wins |
|---|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | +1.65% | 20/24 | +1.97% | 21/24 |
| A | 4 | 2 | +5.19% | 17/24 | +0.06% | 12/24 |
| A | 1 | 44 | +1.90% | 22/24 | +1.59% | 22/24 |
| A | 4 | 44 | +2.11% | 18/24 | +1.27% | 17/24 |
| B | 1 | 2 | +1.18% | 20/24 | +3.34% | 22/24 |
| B | 4 | 2 | +0.15% | 13/24 | +0.67% | 12/24 |
| B | 1 | 44 | +1.37% | 20/24 | +3.16% | 24/24 |
| B | 4 | 44 | +0.02% | 12/24 | -0.22% | 11/24 |

### Client timing with consecutive indexes

The negotiated service and protocol are unchanged. A separate Linux
client reads the eight-byte header and views each eligible result in
the same read-only 2 MiB slot. The ordinary client uses a reusable
receive buffer. Both compute CRC32 over every byte and compare entire
warmup replies. Total time includes SQL, delivery, checking the data
and sending the mapping acknowledgement. Payload time measures
receiving into the buffer or constructing the view, before CRC32.
Medians cover 96 pairs per size on CPUs 3 and 44, both connection
orders and all 24 execution orders per placement and connection order.
The server ran on CPU 2.

| Reply bytes | Socket µs | Negotiated µs | Paired latency | Wins | Socket payload µs | Negotiated payload µs |
|---:|---:|---:|---:|---:|---:|---:|
| 6,020 | 30.95 | 31.35 | +0.39% | 38/96 | 4.49 | 4.48 |
| 96,036 | 69.55 | 60.73 | −13.34% | 96/96 | 18.32 | 0.30 |
| 384,084 | 204.35 | 172.06 | −16.08% | 95/96 | 59.73 | 0.31 |
| 1,536,277 | 716.58 | 546.60 | −23.68% | 96/96 | 267.25 | 0.33 |

The 6,020-byte control stays on the socket in both modes. For the
other sizes the mapping won 287 of 288 comparisons. One server copy
remains to keep speculative output private until the reply is ready.

In both build profiles a client withheld its acknowledgement for
64 rows (192,212 bytes). A separate session committed a change to a
pair key. A second mapped reader held the new 65 rows (195,215 bytes).
The writer then updated all 65 payloads in an open transaction.
SIGKILL and restart retained the committed change alone. Both original
views were byte-identical before and after the restart, and a fresh
mapping returned the committed 65 rows.

### Hot scan controls

Two runs in opposite execution orders compared 24 pairs each at
1,024 rows against 74fc78a. Negative values mean less elapsed time.
The group and point controls improved, while projecting all rows into
first-use and reused buffers cost more. The isolated projection loss
is tracked under I16.

| Prepared operation | First order | Reversed order |
|---|---:|---:|
| prepared_points | -1.88% | -2.80% |
| prepared_replies | -1.39% | -1.47% |
| prepared_dense | -2.08% | -2.42% |
| prepared_groups | -4.13% | -4.86% |
| prepared_project | +3.11% | +3.65% |
| prepared_reuse | +2.31% | +1.59% |
| prepared_first | +0.12% | -0.04% |
| prepared_update | -0.24% | -0.18% |

### Independent durable transactions and recovery

Each row covers 400 individually committed writes and 200 reads, in
the warehouse harness's fixed phase order. These requests include
client traffic, synchronous publication and durable flushes. Every
restart verified all nine tables at generation 402. The final B run
again slowed without serialization conflicts. The data cannot separate
run order, scheduling and storage latency.

| Seed | Clients | Requests/s | Conflicts | p50 ms | p99 ms |
|---|---:|---:|---:|---:|---:|
| A | 1 | 46.46 | 0 | 29.75 | 42.39 |
| A | 2 | 45.86 | 0 | 60.08 | 81.13 |
| A | 4 | 45.66 | 0 | 76.37 | 158.10 |
| B | 1 | 45.95 | 0 | 30.05 | 41.36 |
| B | 2 | 45.83 | 0 | 59.51 | 82.90 |
| B | 4 | 38.62 | 0 | 93.49 | 218.43 |

In the separate atomic batch test, both mapped and ordinary connections
matched every reply and all recovered tables after SIGKILL. The
4,047,926 and 4,048,076 byte recovery results each took 497 ordinary
socket reads. With a negotiated slot each took one eight-byte socket
read following descriptor setup. The small header announces length
and delivery mode. The result stays in the mapping.

The release also passed the host Docker kill and CPU placement checks,
the two-container failover test with one virtual NUMA node each, and
guest resets during open and staged writes and after acknowledgement.
The physical host exposed only node 0. The five analytical queries
completed without engine errors. These checks establish neither
multi-socket scaling nor official TPC scores.

### Isolated first index build

A separate diagnostic placed the same timer around the ORDER_LINE
index builder in 74fc78a and the range version. Both scratch libraries
used rustc optimization level 2 and one code generation unit. Each
execution checked the replay and reported one build of 2,200 keys for
11,000 rows. The clock stopped before printing. The release rates
above contain no diagnostic code. The table gives median microseconds
and median paired changes across 18 pairs per cell.

| Seed | Workers | CPU | Prior µs | Range µs | Change | Wins |
|---|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 282.5 | 206.7 | −27.34% | 18/18 |
| A | 4 | 2 | 249.2 | 172.4 | −31.45% | 18/18 |
| A | 1 | 44 | 278.3 | 203.7 | −26.61% | 18/18 |
| A | 4 | 44 | 255.2 | 180.2 | −28.48% | 18/18 |
| B | 1 | 2 | 282.0 | 202.2 | −29.23% | 18/18 |
| B | 4 | 2 | 245.3 | 169.6 | −30.84% | 17/18 |
| B | 1 | 44 | 276.9 | 199.5 | −27.59% | 18/18 |
| B | 4 | 44 | 253.5 | 174.9 | −30.90% | 17/18 |

The range version won 142/144 pairs. Pooled medians fell from 272.6
to 197.8 µs. The median paired reduction was 28.45%. Other workers
can overlap this work, so the saving need not translate directly into
the same wall-clock reduction for a batch.

### Cursor layout control

In the same diagnostic build, an alternative converted every full
scan and consecutive hit into an absolute range at entry. A separate
two-way source retained the original count or an indexed slice.
The cursor shrank from 40 to 32 bytes. The count and exhaustion
tests passed. Over 36 comparisons rotating all six build orders on
both CPUs, this alternative lost every first and reused projection
against the range implementation by median margins of 17.57% and
17.39%. The optimization was discarded. The diagnostic range build
itself took 1.41% longer than the prior diagnostic for first projection
and 1.17% less for reuse. That differs from the release controls.
This experiment does not establish the cause of the release slowdown.

## Bound numeric inputs, 2026-12-28

The indexed C program reads fields by offset. The numeric SQL JIT
also binds column positions, but the old frame loader still checked
each variable name for ROWNUM on every call. A missing input had
the same binding as ROWNUM. The new loader keeps the input kind
with each binding and reads the current row number on demand.
Both numeric and typed machine code continue to run.

### Matched warehouse rates

The unchanged optimized Clang and prepared replay harnesses used
the same two frozen 600-request traces as the consecutive index
comparison. Preparation includes parsing and JIT publication.
SQL execution includes lazy indexes, replies and cleanup. The
C reference uses native tuning, -O3, full LTO and profile feedback.
Each row gives medians for 15 runs per implementation and CPU is the
first in a consecutive set. All 720 replays passed their read or reply
and final-state checks. Rates are resident requests/s on the adapted
workload, outside the official TPC-C protocol.

Paired throughput versus 2bb9a40 rose 1.08% overall (122/180).
By worker count the changes were +1.17% (47/60), +1.34% (44/60)
and +0.13% (31/60). Four-worker placement differences exceeded
the aggregate change. The rate medians may have a different ordering
than the paired differences, as in B on CPUs 44–47.

| Seed | Workers | CPU | Prior SQL | SQL | Paired change | Wins | Prepare ms | Execute ms | Scan C | Indexed C | Indexed / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 266,865 | 269,078 | +0.70% | 9/15 | 22.525 | 2.230 | 228,964 | 1,176,489 | 4.37× |
| A | 1 | 44 | 267,676 | 271,001 | +1.26% | 12/15 | 22.401 | 2.214 | 223,170 | 1,190,382 | 4.39× |
| A | 2 | 2 | 357,044 | 365,463 | +2.00% | 11/15 | 16.539 | 1.642 | 316,978 | 1,033,560 | 2.83× |
| A | 2 | 44 | 365,919 | 367,622 | +1.08% | 9/15 | 16.297 | 1.632 | 336,691 | 1,010,315 | 2.75× |
| A | 4 | 2 | 584,159 | 570,491 | -3.33% | 5/15 | 11.933 | 1.052 | 261,843 | 740,796 | 1.30× |
| A | 4 | 44 | 660,663 | 658,223 | -0.49% | 6/15 | 11.445 | 0.912 | 297,478 | 926,960 | 1.41× |
| B | 1 | 2 | 267,687 | 270,377 | +1.10% | 12/15 | 22.586 | 2.219 | 222,900 | 1,181,409 | 4.37× |
| B | 1 | 44 | 267,406 | 271,318 | +1.43% | 14/15 | 22.533 | 2.211 | 227,049 | 1,188,373 | 4.38× |
| B | 2 | 2 | 363,463 | 367,085 | +1.63% | 10/15 | 16.393 | 1.634 | 311,363 | 1,049,004 | 2.86× |
| B | 2 | 44 | 360,565 | 365,591 | +1.10% | 14/15 | 16.289 | 1.641 | 318,054 | 1,048,784 | 2.87× |
| B | 4 | 2 | 566,348 | 576,544 | +0.50% | 11/15 | 12.122 | 1.041 | 288,320 | 716,261 | 1.24× |
| B | 4 | 44 | 648,676 | 646,644 | +0.43% | 9/15 | 11.370 | 0.928 | 323,833 | 905,242 | 1.40× |

A separate 576-execution control used all six orders of the three
versions four times per cell. Against 2bb9a40 it measured +1.17%
with one worker (85/96) and +1.25% with four (61/96). Against
74fc78a, before the consecutive index change, the differences were
+4.62% (96/96) and +3.22% (74/96). The one-worker result was
repeatable across the two experiments. The four-worker gain depends
more on placement and run order.

| Seed | Workers | CPU | vs 74fc78a | Wins | vs 2bb9a40 | Wins |
|---|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | +4.00% | 24/24 | +1.24% | 20/24 |
| A | 4 | 2 | +1.93% | 16/24 | +0.44% | 12/24 |
| A | 1 | 44 | +4.29% | 24/24 | +1.24% | 22/24 |
| A | 4 | 44 | +3.27% | 19/24 | +4.54% | 18/24 |
| B | 1 | 2 | +4.73% | 24/24 | +0.95% | 20/24 |
| B | 4 | 2 | +2.68% | 17/24 | +0.14% | 12/24 |
| B | 1 | 44 | +4.94% | 24/24 | +0.93% | 23/24 |
| B | 4 | 44 | +3.64% | 22/24 | +1.71% | 19/24 |

### Prepared row controls

Each binary order covered 24 comparisons of 1,024-row fixtures on
CPUs 2 and 44. The changes are paired elapsed time relative to
2bb9a40. Negative values mean less time. Binding and execution
allocation counts, growth, frees and bytes matched on both warehouse
traces at one and four workers. Each group of sixteen unordered
projection statements traced just two munmap calls on first use
and two with reused output. No per-row syscall was observed.

| Operation | First order | Wins | Reversed order | Wins |
|---|---:|---:|---:|---:|
| prepared_points | -2.37% | 19/24 | -1.76% | 20/24 |
| prepared_replies | -3.95% | 22/24 | -3.59% | 24/24 |
| prepared_dense | -0.52% | 13/24 | +0.31% | 11/24 |
| prepared_groups | +0.48% | 8/24 | +2.09% | 6/24 |
| prepared_project | -1.81% | 17/24 | -2.09% | 20/24 |
| prepared_reuse | -0.30% | 13/24 | -0.34% | 12/24 |
| prepared_first | -2.30% | 22/24 | -3.32% | 23/24 |
| prepared_update | -3.35% | 20/24 | -3.10% | 18/24 |

### Mapped replies with bound inputs

Using the same 2 MiB slot, client placements, connection order,
byte checks and CRC32 as the [prior local comparison](#client-timing-with-consecutive-indexes),
all 288 eligible pairs favored in-place consumption. Total latency
includes query execution. Payload time stops before the client scans
the bytes for CRC32. It measures the creation of a view on mapped
results. One server copy remains. This compares transports within
the new build. It does not attribute their difference to binding.

| Reply bytes | Socket µs | Negotiated µs | Paired latency | Wins | Socket payload µs | Negotiated payload µs |
|---:|---:|---:|---:|---:|---:|---:|
| 6,020 | 31.40 | 31.17 | +0.05% | 45/96 | 4.56 | 4.59 |
| 96,036 | 68.44 | 57.38 | −16.45% | 96/96 | 18.54 | 0.30 |
| 384,084 | 204.87 | 165.84 | −19.45% | 96/96 | 67.00 | 0.31 |
| 1,536,277 | 715.35 | 521.10 | −27.02% | 96/96 | 265.56 | 0.32 |

Both modes keep the 6,020-byte control on the socket. In both build
profiles, two clients held separate unacknowledged mappings across
SIGKILL. Each retained its own bytes. Restart retained the committed
change to the pair key and discarded 65 uncommitted updates.

### Input checks and projection shapes

Separate diagnostic builds reset counters directly before execute.
The old frame loader classified 13,360 names on A and 13,372 on B,
all with slot entries. At one and four workers, the new build read
the same number of bound inputs with zero name classifications.
Neither release executable contained these counters.

A second driver linked the two release libraries to a narrower
version of the row fixture. It prepared 16 identical statements on
1,024 rows, then executed into fresh or reused output. Each pair
compared all replies with standalone SQL and compared the result
bytes between versions. There were 24 alternating pairs per CPU,
on 2 and 44. Times are median microseconds per 16 statements.
A negative paired change means less time.

The reject case selects ID and LABEL with QTY < 0 and produces no
rows. Literal uses 1 = 1. Number and text select just ID or LABEL
with QTY >= 0. Mixed selects both with that filter. Rownum uses
ROWNUM > 0. Two combines the QTY and ID nonnegative tests. Long
also tests ROWNUM > 0. All but reject return 1,024 rows.

| Shape | 2bb9a40 µs | Bound inputs µs | Paired change | Wins |
|---|---:|---:|---:|---:|
| reject_fresh | 271.20 | 260.01 | -5.08% | 48/48 |
| reject_reused | 266.20 | 253.21 | -5.24% | 48/48 |
| literal_fresh | 1108.31 | 1171.46 | +5.48% | 3/48 |
| literal_reused | 649.35 | 710.40 | +10.36% | 1/48 |
| number_fresh | 560.08 | 585.72 | +4.25% | 12/48 |
| number_reused | 552.04 | 564.86 | +1.88% | 15/48 |
| text_fresh | 494.53 | 515.06 | +4.60% | 14/48 |
| text_reused | 482.79 | 505.38 | +4.36% | 14/48 |
| mixed_fresh | 828.28 | 864.60 | +4.18% | 4/48 |
| mixed_reused | 696.49 | 739.52 | +5.79% | 1/48 |
| rownum_fresh | 708.90 | 729.50 | +2.49% | 10/48 |
| rownum_reused | 700.76 | 731.33 | +3.92% | 8/48 |
| two_fresh | 830.76 | 808.46 | -2.75% | 46/48 |
| two_reused | 822.72 | 801.90 | -2.67% | 43/48 |
| long_fresh | 1092.39 | 931.32 | -14.80% | 48/48 |
| long_reused | 1084.60 | 922.73 | -14.91% | 48/48 |

#### Mixed projection crossover

The narrower driver and the standard row driver disagree for the
same mixed SQL. Running all four executables in all 24 orders on
each CPU reproduced the difference. Both drivers linked the same
release libraries. The surrounding fixtures, process state and
code addresses differ. The generated candidate and two-field stream
helpers had equal lengths across binaries. This is insufficient to
attribute the difference to code alignment or any single cause.

| Driver | Buffers | 2bb9a40 µs | Bound inputs µs | Paired change | Wins |
|---|---|---:|---:|---:|---:|
| Standard | First | 820.31 | 806.35 | −2.11% | 34/48 |
| Standard | Reused | 784.88 | 784.13 | −0.89% | 27/48 |
| Narrower | First | 831.66 | 868.91 | +4.61% | 2/48 |
| Narrower | Reused | 694.16 | 741.49 | +6.04% | 2/48 |

The prepared warehouse comparisons and the two- and three-input
controls support retaining the binding. I16 remains open for full
projections. There is no general claim of faster rendering.

### Independent client commits after numeric binding

These requests include publication and durability in a separate
server process. Every run matched 400 commits and 200 reads. After
SIGKILL, all nine recovered tables matched at generation 402.

| Seed | Clients | Requests/s | Conflicts | p50 ms | p99 ms |
|---|---:|---:|---:|---:|---:|
| A | 1 | 45.57 | 0 | 30.43 | 42.76 |
| A | 2 | 45.56 | 0 | 60.30 | 80.27 |
| A | 4 | 45.69 | 0 | 73.62 | 158.32 |
| B | 1 | 43.32 | 0 | 29.82 | 57.54 |
| B | 2 | 32.04 | 0 | 84.40 | 123.31 |
| B | 4 | 31.64 | 0 | 130.59 | 227.48 |

A separate B trace of fsync and rename again missed the untraced
slowdown. It reached 42.29, 41.60 and 41.20 requests/s. The interval
union counts overlapping replica calls only once. Excluding two
initializations, each run synchronously completed 4,610 fsync calls
and recovered the expected generation. These traced timings include
instrumentation overhead. They locate a cost without establishing
the cause of I27.

| Clients | Replica s | Manifest s | Root s | Total wall s | In fsync |
|---:|---:|---:|---:|---:|---:|
| 1 | 4.981 | 2.568 | 2.566 | 14.186 | 71.3% |
| 2 | 4.993 | 2.563 | 2.563 | 14.424 | 70.1% |
| 4 | 4.969 | 2.594 | 2.577 | 14.564 | 69.6% |

The host Docker kill, virtual two-node promotion and cold restart,
and guest reset checks passed. The host exposes only physical node 0.
The five analytical queries completed without engine errors.

## Grouped durable publication, 2026-12-28

### Stage measurements

Instrumented a private copy of 4afd55f at transaction execution, lock
acquisition, encoding and writes, grouped fsync, temporary marker and
rename plus root sync. Replayed A, B, B, A in order. Each replay used
one, two and four clients and checked generation 402 and nine recovered
tables at each client count. Times below are seconds, summed over
400 sequential commits. The two hundred read requests, connection
traffic and scheduling also contribute to wall time. Queued writers
can wait concurrently, so their waits are excluded from the sums.

| Trace and clients | SQL | Lock | Stage | Replicas | Marker | Root | Wall |
|---|---:|---:|---:|---:|---:|---:|---:|
| First A, 4 | 1.462 | 0.236 | 0.716 | 5.078 | 2.594 | 2.581 | 13.518 |
| First B, 4 | 1.367 | 0.363 | 0.769 | 8.100 | 4.051 | 3.838 | 19.250 |
| Second B, 4 | 1.450 | 0.287 | 0.741 | 7.599 | 3.926 | 3.785 | 18.620 |
| Second A, 4 | 1.399 | 0.289 | 0.741 | 6.760 | 3.451 | 3.322 | 16.688 |

Five commits per workload needed replica directory syncs. Where names
are established and CURRENT.next is newly created, its fsync can
overlap the last group of replica file syncs. On a four-table update
with 120 ms injected delays, the old live trace showed two successive
calls of 134 and 128 ms. The grouped release traced overlapping calls
of 129 and 137 ms, then rename. These injected durations test order
only. The server still waits for root sync before acknowledging.

### Resident control

Used the two frozen 600-request traces and the existing four-way
rotation, 15 rounds per placement. Timed execution of already prepared
SQL separately from preparation. The two Clang controls used the same
data and worker counts. All 720 outputs matched. The median paired
change in the resident path was −0.33% with 80 wins in 180 pairs.
No storage routines are on this timed path.

| Trace | Workers | First CPU | Prior SQL/s | SQL/s | Paired | Wins | Prepare ms | Execute ms | Scan C/s | Indexed C/s | Indexed lead |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 269,464 | 269,149 | -0.62% | 4/15 | 22.431 | 2.229 | 219,385 | 1,206,324 | 4.48× |
| A | 1 | 44 | 271,115 | 270,770 | -0.03% | 7/15 | 22.305 | 2.216 | 223,926 | 1,199,244 | 4.43× |
| A | 2 | 2 | 368,748 | 364,886 | -1.15% | 2/15 | 16.174 | 1.644 | 300,916 | 1,038,938 | 2.85× |
| A | 2 | 44 | 368,134 | 365,686 | -1.34% | 6/15 | 16.119 | 1.641 | 315,866 | 1,013,942 | 2.77× |
| A | 4 | 2 | 576,404 | 575,833 | +0.87% | 8/15 | 12.079 | 1.042 | 262,297 | 715,644 | 1.24× |
| A | 4 | 44 | 651,384 | 645,403 | -2.79% | 6/15 | 11.428 | 0.930 | 326,390 | 958,425 | 1.49× |
| B | 1 | 2 | 218,483 | 234,592 | -0.21% | 7/15 | 27.004 | 2.558 | 196,420 | 1,057,634 | 4.51× |
| B | 1 | 44 | 271,923 | 271,488 | +0.03% | 8/15 | 22.390 | 2.210 | 223,930 | 1,193,773 | 4.40× |
| B | 2 | 2 | 368,969 | 369,244 | +0.26% | 9/15 | 16.196 | 1.625 | 301,522 | 1,027,010 | 2.78× |
| B | 2 | 44 | 366,833 | 367,768 | +0.45% | 11/15 | 16.159 | 1.631 | 305,958 | 1,036,502 | 2.82× |
| B | 4 | 2 | 462,941 | 331,340 | -2.44% | 6/15 | 17.828 | 1.811 | 263,439 | 671,288 | 2.03× |
| B | 4 | 44 | 641,731 | 616,686 | -0.63% | 6/15 | 11.276 | 0.973 | 329,930 | 960,081 | 1.56× |

### Untraced commit throughput

Used identical optimized failover test drivers with the prior and
grouped release servers. For each trace and each client count, start
fresh, execute 400 writes and 200 reads, kill the primary, and check
generation 402 and all nine tables. The first pass ran prior then
grouped for A, grouped then prior for B. Reverse both comparisons in
the second pass. Each cell measures a whole workload. Requests/s
counts reads as well as writes. This is an internal warehouse replay,
outside the scope of a published TPC-C score.

| Trace | Clients | Prior/s | Grouped/s | Change | Prior p99 ms | Grouped p99 ms | Conflicts prior / grouped |
|---|---:|---:|---:|---:|---:|---:|---:|
| primary | 1 | 45.97 | 57.58 | +25.3% | 43.2 | 37.0 | 0 / 0 |
| primary | 2 | 45.65 | 56.88 | +24.6% | 84.7 | 67.7 | 0 / 0 |
| primary | 4 | 45.15 | 55.85 | +23.7% | 156.0 | 134.2 | 0 / 0 |
| second | 1 | 32.46 | 49.82 | +53.5% | 65.3 | 47.7 | 0 / 0 |
| second | 2 | 31.13 | 40.70 | +30.7% | 143.0 | 92.7 | 0 / 0 |
| second | 4 | 32.82 | 40.40 | +23.1% | 211.3 | 176.2 | 0 / 0 |
| second-reverse | 1 | 33.27 | 40.81 | +22.7% | 58.1 | 48.5 | 0 / 0 |
| second-reverse | 2 | 31.40 | 40.80 | +29.9% | 120.0 | 90.5 | 0 / 0 |
| second-reverse | 4 | 32.41 | 40.74 | +25.7% | 216.4 | 176.2 | 0 / 0 |
| primary-reverse | 1 | 33.12 | 41.09 | +24.1% | 62.7 | 48.5 | 0 / 0 |
| primary-reverse | 2 | 32.47 | 41.64 | +28.2% | 117.8 | 87.2 | 0 / 0 |
| primary-reverse | 4 | 32.87 | 41.50 | +26.3% | 215.5 | 164.5 | 0 / 0 |

The grouped version won all 12 pairs, with a median throughput
increase of **25.48%**. All 24 runs verified the committed rows after
promotion and again after cold restart. Each kill interrupted an
additional uncommitted warehouse update. The two storage latency
regimes persisted. The 53.5% pair crossed regimes, so use the full
distribution for context. These results apply to this host and storage.

## In-place Rust client, 2026-12-28

The Rust library can now pass an application the bytes at the
read-only mapping address. A socket-pair test compares addresses,
checks the inline allocation stays at zero and observes no ACK inside
the callback. The server still makes one copy of authorized output.
Inline responses reuse a separate high-water buffer.

To reproduce the end-to-end latency check on an idle CPU pair, run
the ignored release test. The fixture runs the actual primary and two
persistent client connections. Both execute identical SELECTs on
512 resident rows of UTF-8 data and compare every byte with the
ordinary response. Warm both paths before timing, alternate order
over 16 pairs per size and repeat on CPUs 44–45. The server and
client share the allowed CPU pair. Results include request transport,
SQL, result generation, validation and any ACK. The ordinary client
also reuses its receive buffer. This measures the client interface,
separately from the prepared execution comparison.

```sh
taskset -c 2-3 cargo test --release --locked --test failover \
  replies::compare_shared_client_with_reused_socket_buffer -- \
  --exact --ignored --nocapture
```

| Bytes | Socket µs | Shared session µs | Paired time change | Shared wins |
|---:|---:|---:|---:|---:|
| 3,020 | 25.16 | 24.49 | -2.31% | 23/32 |
| 96,052 | 49.58 | 33.97 | -31.90% | 32/32 |
| 384,149 | 125.28 | 57.78 | -53.84% | 32/32 |
| 1,536,533 | 423.86 | 146.13 | -65.40% | 32/32 |

Mapped responses won 96 of 96 pairs at these placements. The 3,020-byte
control was inline on both connections. The percentages are the medians
of per-pair changes. The first two time columns give independent medians.
The ordinary socket client read straight into the preallocated payload.
The shared client negotiated a 2 MiB slot once per connection. Setup,
the cost of retaining pages and any later application copy are outside
this measurement. These are local query latencies. Pipe output and
single-use connections may favor the normal client.

The separate CLI receive trace observed 4,047,926 and 4,048,076 bytes
on the two warehouse recovery queries. Each shared client read an
eight-byte header and used one mapping. The ordinary clients each made
497 reads including the payload. All nine recovered tables matched.

## Native mutation loop, 2026-12-28

The handwritten C reference processes each selected stock item in one
pass. The old generated mutation loop called back separately to fetch
a position, evaluate the filter and stage the write. An additional fetch
detected the end. Reused the exact-size source cursor from projection
to finish on the last candidate. The JIT selects the action at compile
time and controls each iteration. Filters and SET expressions read the
original row. Uniqueness, NULL checks and undo still run.

### Counted calls and prepared execution

Two separate diagnostic builds counted actual entries from generated
code for the mutation context only. Reset counters after preparation
and keep instrumentation out of all throughput measurements. On both
seeds at one and four workers, 2,300 mutations processed 3,500 input
rows. Calls went from 11,500 to 3,500, down 69.57%. A separate CLI
fixture traced the generated driver shrinking from 83 bytes for INSERT
and 122 for UPDATE and DELETE to 50 for all three. Those lengths
exclude the called runtime and scalar programs.

Rebuilt the handwritten C controls with Clang 21.1.8, native target
and tuning, -O3, full LTO and a per-trace profile trained on both
four-worker access paths. Checked 1–16 indexed workers, sanitizers,
invalid inputs and a changed payment. Both programs use the same 600
warehouse requests per trace, initial values, reads and final state.
The SQL clock starts after strict preparation. Thread launch, output
and worker completion are timed. This in-memory replay has no durable
commit or client traffic. These rates are internal comparisons.

All 720 executions across 12 cells matched the result oracles. Rotated
prior SQL at 98160f6, current SQL, indexed C and scan C over 15 rounds
per placement. The first CPU identifies a consecutive set. Times
are medians, with paired throughput changes computed per round.

| Trace | Workers | First CPU | Prior SQL/s | SQL/s | Paired | Wins | Prepare ms | Execute ms | Scan C/s | Indexed C/s | Indexed lead |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 270,423 | 268,419 | -0.83% | 4/15 | 22.446 | 2.235 | 226,560 | 1,188,453 | 4.43× |
| A | 1 | 44 | 270,313 | 268,949 | -0.56% | 3/15 | 22.405 | 2.231 | 226,245 | 1,184,315 | 4.40× |
| A | 2 | 2 | 365,312 | 363,238 | -0.14% | 5/15 | 16.590 | 1.652 | 311,728 | 1,052,901 | 2.90× |
| A | 2 | 44 | 367,586 | 368,368 | +0.03% | 9/15 | 16.255 | 1.629 | 294,997 | 1,039,092 | 2.82× |
| A | 4 | 2 | 514,931 | 507,435 | +2.80% | 9/15 | 14.837 | 1.182 | 257,291 | 699,590 | 1.38× |
| A | 4 | 44 | 662,364 | 650,980 | -1.15% | 7/15 | 11.521 | 0.922 | 317,014 | 951,218 | 1.46× |
| B | 1 | 2 | 267,806 | 268,966 | -0.16% | 7/15 | 22.601 | 2.231 | 223,296 | 1,173,821 | 4.36× |
| B | 1 | 44 | 269,904 | 269,742 | -0.11% | 7/15 | 22.564 | 2.224 | 226,898 | 1,179,486 | 4.37× |
| B | 2 | 2 | 367,938 | 365,477 | -1.08% | 4/15 | 16.494 | 1.642 | 325,564 | 1,067,486 | 2.92× |
| B | 2 | 44 | 366,683 | 365,671 | -0.40% | 7/15 | 16.234 | 1.641 | 355,446 | 1,062,637 | 2.91× |
| B | 4 | 2 | 566,941 | 580,151 | +3.16% | 9/15 | 12.019 | 1.034 | 267,188 | 725,052 | 1.25× |
| B | 4 | 44 | 643,377 | 634,535 | -0.60% | 6/15 | 11.499 | 0.946 | 368,579 | 955,910 | 1.51× |

The median paired throughput change was −0.35%, 77 wins of 180.
The reduction in native calls did not establish a warehouse gain.
Four workers on CPUs 44–47 reached 650,980 and 634,535 requests/s.
Indexed C retained a 1.46× and 1.51× lead on these placements.

### Row controls

Alternated release binaries on CPUs 2 and 44, with 24 pairs for
each case at size 1,024. Times are microseconds per group. Each
prepared case uses Batch::prepare_executable before timing. Lower
is faster. See tests/benchmark/tpcc/costs/rows.rs for the assertions.

| Operations in the measured group | Prior µs | New µs | Paired time change | Wins |
|---|---:|---:|---:|---:|
| 1,024 two-column point updates | 264.25 | 250.34 | −5.02% | 22/24 |
| 1,024 mixed inserts and updates | 1,802.52 | 1,705.45 | −5.50% | 24/24 |
| 16 prepared updates of all rows | 658.54 | 616.30 | −6.02% | 20/24 |
| 64 standalone updates rejecting all | 1,265.21 | 1,277.33 | +0.79% | 7/24 |
| 64 standalone updates matching all | 3,185.20 | 3,007.36 | −5.88% | 23/24 |
| 128 indexed point updates | 210.88 | 207.33 | −1.90% | 19/24 |
| 4 full updates with primary key checks | 215.69 | 203.67 | −5.72% | 22/24 |

The point control used 12 allocations, zero reallocations and six
munmap calls. The full prepared control used 12 allocations, ten
reallocations and three munmap calls. The point control made four munmaps at
64 and 256. The full prepared control made three at each size. The standalone full update loop
performed no syscalls. The one-worker warehouse execution recorded
1,744 allocations and 24 munmaps on each trace. With four workers
the counts were 1,773 allocations and 87 calls including thread and
mapping management. No per-candidate syscall was seen.

### Semantic and recovery controls

All 250 tests passed in each build profile. The new call-count tests
cover an empty target, a missing indexed key, a rejected residual, a
full scan and a late duplicate key. The failed prepared batch stopped
after six candidates and restored its initial table. The CLI control
matched every prior result including rollback, NULL and unique errors.
Both traces passed socket and mapped output comparisons after SIGKILL.
The physical host supplied node 0. A guest ran one Docker member per
virtual NUMA node and verified kill, promotion, rejoin, failback and
cold recovery. Guest power loss recovered generation 8 with balances
45 and 255 and seven ledger entries. Five analytical smoke queries
completed without engine errors. This does not qualify physical
multi-socket placement or an audited TPC run.

### Same-binary control

Repeated 576 SQL replays at one and four workers. Each of 192 groups
used two byte-identical copies of the prior executable and one fused
build, with all six executable orders equally represented per cell.
Each of the three runs loaded the same trace and checked the same
results. Median paired throughput changes follow. The last two columns
use the two different copies as the denominator.

| Workers | Groups | Copy 1 vs copy 2 | Fused vs copy 1 | Fused vs copy 2 |
|---|---:|---:|---:|---:|
| 1 | 96 | −0.88% | +1.26% | −0.04% |
| 4 | 96 | −0.48% | +1.18% | +0.14% |

The differences between copies exceeded the absolute change in the
first warehouse comparison. Interpret the warehouse result as
inconclusive. The focused write tests directly exercise the changed
loop and show a clearer benefit.

### Prior statement order and first-touch cost

A separate copy of the row driver selected one of five prefixes at
runtime in the same executable per version. Compared 2bb9a40,
98160f6 and the fused build in all six orders across CPUs 2 and 44.
Each case used 24 groups of three, with 16 prepared statements over
1,024 rows per measurement. Lookups includes the point and mixed
write controls followed by dense and grouped lookups. Standard also
includes the two smaller fixtures. The final three columns compare
paired times against 98160f6. Negative means faster.

| Prefix | First projection µs | Reused µs | Full updates µs | First change | Reuse change | Update change |
|---|---:|---:|---:|---:|---:|---:|
| None | 1,252.9 | 785.6 | 613.6 | +4.87% | +6.25% | −6.88% |
| Reads | 1,254.1 | 763.9 | 616.5 | +5.10% | +4.33% | −5.66% |
| Lookups | 761.6 | 760.7 | 608.5 | +3.87% | +4.60% | −6.30% |
| Lookups then reads | 788.3 | 773.0 | 607.5 | +4.10% | +4.11% | −6.50% |
| Standard | 792.9 | 760.5 | 620.4 | +3.95% | +2.68% | −6.15% |

In another 160 runs of the exact prior and fused executables the
median minor fault count was 264 on the first projection for the first
two prefixes and zero for all other prefixes. Reuse and updates had
zero faults throughout. A resident source table does not guarantee
resident output pages. This explains a difference between prefixes
but cannot explain the reused-buffer difference between builds.

The unmodified row driver showed the opposite projection result
(−20.14% first use and −20.87% reuse). Keep I16 open. The projection
path was unchanged in source and the direction depends on the linked
driver. Full updates improved in all five sequences and in the
unmodified control. Retain the change for those repeated write gains.

## Scoped worker indexes, 2026-12-28

The handwritten C loop retains its STOCK cell locations while changing
quantity, count and year-to-date totals. SQL instead removed and
recreated a weak table reference for every surviving index. The strict
batch binder already assigns each table to one uninterrupted group
with a private index directory. Writable groups now retain compatible
indexes until that group ends. The storage layer still checks external
ownership on every write. No new memory fence or unsafe access.

### Counted operations

Two instrumented copies of the replay driver used thread-local counters
and timed the replacement path, including key checks, copy-on-write,
swaps, token operations and diagnostic overhead. Alternated the copies
ten times per seed at one and four workers on CPUs 44–47, checking
every result. All 80 processes recorded 1,800 replacement calls.
Before the change, each trace dropped and recreated 1,900 weak tokens
across updates and appends. Both counts fell to zero. At the replacement
point no other strong or weak observers remained on this workload.
The tests separately keep external readers alive.

| Worker and seed | Statements | Replacements | Prior token pairs | Replacement µs before | Replacement µs after |
|---|---:|---:|---:|---:|---:|
| One worker A | 4,851 | 1,800 | 1,900 | 116.21 | 95.95 |
| One worker B | 4,852 | 1,800 | 1,900 | 116.86 | 95.45 |
| STOCK, both | 2,100 | 1,000 | 1,000 | 64.85 | 51.52 |
| ITEM, both | 1,000 | 0 | 0 | 0 | 0 |
| ORDERS, CUSTOMER, HISTORY, both | 900 | 300 | 500 | 27.39 | 23.80 |
| DISTRICT, ORDER_LINE, WAREHOUSE A | 851 | 500 | 400 | 29.46 | 23.94 |
| DISTRICT, ORDER_LINE, WAREHOUSE B | 852 | 500 | 400 | 29.37 | 23.69 |

Medians of the full instrumented 900-statement worker rose from 680
to 705 µs, while STOCK went from 649 to 645 µs. The timer covers
only the native worker entry, excluding its final cleanup and the
coordinator. Shorter replacements alone cannot establish a throughput
gain. Use independent uninstrumented comparisons below.

### Prepared warehouse throughput

The comparison reused the two frozen 600-request traces and prior
release at 8cd1d61. Rebuilt both reference binaries with Clang 21.1.8
using -O3, native tuning, full LTO and profile feedback trained on
the scan and indexed paths. Checked indexed execution with 1–16
workers, ASan and UBSan, malformed inputs and the payment sensitivity
control. Each SQL process checked every reply, canonical read and
final table. Each C run checked the same reads and database state.
The timing interval excludes preparation and includes worker launch
and completion. This is the internal resident workload without
durable commit or client transport. Rates are requests per second.

Rotated all four binaries for 15 rounds per placement and worker
count. The CPU is the first core of a consecutive set. Rates and
times are independent medians. The change column compares paired
SQL rates, so its sign can differ from a ratio of medians.

| Seed | Workers | CPU | Prior SQL | Scoped SQL | Change | Wins | Prep ms | Execute ms | Scan C | Indexed C | C / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 198,571 | 217,236 | +2.15% | 10/15 | 26.114 | 2.762 | 187,814 | 964,837 | 4.44× |
| A | 1 | 44 | 260,335 | 263,560 | +0.60% | 9/15 | 22.497 | 2.277 | 226,240 | 1,195,951 | 4.54× |
| A | 2 | 2 | 285,032 | 287,221 | -1.38% | 4/15 | 21.001 | 2.089 | 245,194 | 816,643 | 2.84× |
| A | 2 | 44 | 353,980 | 354,125 | -0.38% | 7/15 | 16.396 | 1.694 | 304,350 | 1,034,920 | 2.92× |
| A | 4 | 2 | 365,233 | 405,103 | +10.26% | 9/15 | 15.392 | 1.481 | 231,762 | 658,865 | 1.63× |
| A | 4 | 44 | 642,804 | 653,873 | -0.92% | 6/15 | 11.242 | 0.918 | 325,066 | 985,641 | 1.51× |
| B | 1 | 2 | 185,379 | 197,058 | +0.61% | 8/15 | 28.501 | 3.045 | 157,726 | 828,804 | 4.21× |
| B | 1 | 44 | 265,858 | 264,741 | -0.40% | 4/15 | 22.399 | 2.266 | 228,098 | 1,204,394 | 4.55× |
| B | 2 | 2 | 303,936 | 286,442 | -3.93% | 4/15 | 20.347 | 2.095 | 280,545 | 868,282 | 3.03× |
| B | 2 | 44 | 363,678 | 363,294 | -0.32% | 7/15 | 16.033 | 1.652 | 342,180 | 1,072,722 | 2.95× |
| B | 4 | 2 | 357,756 | 403,346 | +25.26% | 11/15 | 15.401 | 1.488 | 259,680 | 687,228 | 1.70× |
| B | 4 | 44 | 643,412 | 647,013 | -1.44% | 7/15 | 11.166 | 0.927 | 347,613 | 950,488 | 1.47× |

Across 720 executions the paired median was −0.20% with 86 wins
in 180 pairs. On four cores starting at CPU 2, individual seed
medians moved +10.26% and +25.26%. On CPUs 44–47 they moved
−0.92% and −1.44%. Both sets use distinct physical cores on node 0.
There is no established overall improvement on the warehouse workload.

### Row controls and overhead

The allocation meter counted 1,744 allocations on both one-worker
traces and 1,773 on both four-worker traces. The separate syscall
trace saw 24 unmaps with one worker, and 92 or 88 calls including
worker setup and synchronization with four. Standalone update controls
made no syscalls in the measured loops.

For 24 alternating pairs at size 1,024 across CPUs 2 and 44, the mixed
prepared insert and update control took 0.67% less time (20 wins).
The one-row point control took 4.18% less (21 wins), but it has no
index. Prepared full updates took 0.37% less (13 wins). The standalone
all-rejected case took 0.44% less (16 wins). Reused prepared projection
fell by 5.52% while isolated formatting increased by 10.40%. The
formatting implementation was unchanged. Keep I16 open.

### Transaction and recovery coverage

The strict prepared worker test proves exactly one index build across
two reads and two writes, no internal version tokens, and invalidation
of a live external weak handle. Its control uses one versioned index.
A second test compares sorted first-row reads, changes to keys and
payloads, appends, a late duplicate key failure and savepoint rollback
on two 128-row tables with one and two workers. All 252 tests passed
in each of debug and release, as did the mapped borrow check.

The HA service calls Batch::prepare. Its recovery tests cover the
versioned path. Both traces recovered their full replies and nine
tables through the socket and mapped clients. The mapped client
received only the 8-byte header on the socket for each recovered
payload of 4,047,926 and 4,048,076 bytes. Publication fault tests,
a physical node 0 run, a killed single Docker member, two virtual
NUMA nodes with one container each, promotion, rejoin, failback,
cold recovery and guest resets around publication all passed.
The five analytical smoke queries completed. Multi-socket production
qualification remains outstanding.

### Same-binary control

Checked byte equality of two copies of the previous prepared executable.
Rotated both and the new executable over all six permutations four
times per seed, placement and worker count. All 576 runs passed.
The copy columns show median signed and median absolute differences
between the two identical binaries. The new rate is compared against
the arithmetic mean of the two prior rates within each triple.

| Workers | First CPU | Triples | Copy difference | Absolute difference | Scoped change | Scoped wins |
|---|---|---:|---:|---:|---:|---:|
| 1 | 2 | 48 | +0.47% | 0.79% | -0.23% | 22 |
| 1 | 44 | 48 | +0.55% | 0.70% | +0.01% | 25 |
| 1 | Both | 96 | +0.55% | 0.72% | -0.02% | 47 |
| 4 | 2 | 48 | -0.29% | 4.10% | -0.32% | 22 |
| 4 | 44 | 48 | -0.90% | 2.54% | -0.04% | 24 |
| 4 | Both | 96 | -0.70% | 2.86% | -0.18% | 46 |

Neither the overall change nor the large initial gains on CPUs 2–5
survived this control. The benefit established by the counters is
less reference-count work in the mutation path.

### Isolating the prepared table groups

Split the actual workload by bound table name, retaining order within
each group. Reused the replay parser, preparation, reply buffers,
canonical reader and snapshot checker. Prepared one group at a time
with one worker, timing only execute_into with a fresh reply buffer.
Restored SQL order by ordinal outside the interval and checked every
reply, read and final table together. Rotated the eight groups through
all starting positions twice on each seed and CPU (2 and 44), reversing
binary order for the second pass. The resulting 128 processes provided
64 matched pairs per table. The extra batch boundaries and absence of
concurrent workers make these diagnostics unsuitable for adding up
into a warehouse throughput estimate.

| Table | Statements | Prior µs | Scoped µs | Paired change | Wins |
|---|---:|---:|---:|---:|---:|
| STOCK | 2,100 | 572.29 | 543.60 | −3.62% | 64/64 |
| ITEM | 1,000 | 331.86 | 334.32 | +0.43% | 28/64 |
| ORDERS | 500 | 363.92 | 359.59 | −1.21% | 47/64 |
| DISTRICT | 400 | 96.74 | 91.18 | −5.75% | 55/64 |
| ORDER_LINE | 351 or 352 | 405.45 | 392.98 | −3.29% | 61/64 |
| CUSTOMER | 300 | 205.61 | 204.27 | +0.07% | 30/64 |
| HISTORY | 100 | 21.73 | 22.23 | +2.70% | 16/64 |
| WAREHOUSE | 100 | 74.17 | 73.47 | −0.83% | 41/64 |

Retain the scoped path for the repeated STOCK, DISTRICT and ORDER_LINE
gains. HISTORY appends without an index. Recheck that small penalty
with a separate append-only control before attributing it to ownership.

### Index construction follow-up

Instrumented Grid::build and the following single-column fallback in a
separate optimized diagnostic copy. Used 12 verified processes per seed
at one and four workers on CPUs 44–47. Measured each call before printing.
Both seeds build three grids with a constant warehouse coordinate, discard
the gathered integer pairs and reread the table for primary buckets.

| Columns | Rows | Grid µs, one worker | Fallback µs | Grid µs, four workers | Fallback µs |
|---|---:|---:|---:|---:|---:|
| STOCK item and warehouse | 1,000 | 11.46 | 3.66 | 13.88 | 3.58 |
| DISTRICT ID and warehouse | 10 | 0.36 | 0.10 | 0.55 | 0.13 |
| ORDERS district and warehouse | 2,200 | 10.15 | 29.37 | 10.71 | 29.69 |

For comparison, the successful ORDER_LINE grid over 11,000 rows
took 197.36 and 167.57 µs. This measurement includes neither the
first predicate nor formatting. The next construction experiment
can reuse the already checked primary integers in the constant case.
Keep the residual test on both columns.

## Reusing gathered index keys, 2026-12-28

The indexed C reference checks the warehouse layout once and addresses
STOCK and DISTRICT by item or district ID. The SQL builder already
gathers both integer coordinates to find the grid bounds. When the
second coordinate was constant, it discarded the array and rescanned
the original table to make primary buckets. This release uses the
checked primary coordinates directly, retaining the signed first key
and preserving input order. The SQL residual continues to check both
columns on every probe. No assumption about a particular warehouse
or its future writes enters the plan.

### First build and fallback

In two separate optimized diagnostic builds, timed construction from
before the grid attempt to availability of usable buckets, including
fallback. Logged after stopping the timer. Ran 12 alternating pairs
per seed, worker count (1 or 4) and CPU set (starting on 2 or 44).
All 192 executions matched the frozen oracles. Each observed nine
index builds with matching cardinalities. The three constant cases
each skipped the second table visit on all 96 new runs.

| Index or sum within a run | Prior µs | Current µs | Median paired time change | Wins |
|---|---:|---:|---:|---:|
| ORDERS by district | 33.961 | 21.096 | −37.57% | 86/96 |
| STOCK by item | 18.691 | 16.171 | −10.34% | 68/96 |
| DISTRICT by ID | 0.626 | 0.776 | +11.47% | 33/96 |
| All three affected builds | 55.301 | 41.901 | −25.89% | 85/96 |
| ORDERS by customer and district | 51.484 | 56.614 | +5.19% | 33/96 |
| ORDER_LINE by order and district | 218.522 | 224.809 | +2.05% | 42/96 |
| All nine builds | 461.846 | 456.495 | −0.53% | 50/96 |

Times are independent medians. The sums include work on concurrent
workers. At four workers the paired sum of all nine builds rose
1.26% on CPUs 2–5 and 5.72% on 44–47. At one worker it fell 1.87%
and 2.58%. These sums do not measure critical-path latency.

### Prepared warehouse performance

Compared prior release 87da28a and the new release with both handwritten
C paths using the same two frozen 600-request traces. Trained Clang
21.1.8 on both verified four-worker paths for each seed and rebuilt
with -O3, native target and tuning, and full LTO. Included the 1–16
worker, malformed input, changed payment and sanitizer checks.
Rotated four processes over 15 rounds per cell. Each SQL run verified
all replies, canonical reads and nine final tables. C checked the same
reads and final state. All 720 runs passed.

Rates are internal in-memory requests per second. Parsing, binding and
native compilation finish before execution timing. Worker startup,
execution, result production and worker completion are timed. These
figures exclude network and durable publication and are not tpmC.
The CPU column gives the first of consecutive cores. Rate and time
columns are medians. Change is the median of paired SQL rate changes.

| Seed | Workers | CPU | Prior SQL | Current SQL | Change | Wins | Prep ms | Execute ms | Scan C | Indexed C | C / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 267,346 | 274,252 | +3.00% | 15/15 | 22.468 | 2.188 | 226,171 | 1,177,110 | 4.29× |
| A | 1 | 44 | 268,169 | 275,664 | +2.68% | 14/15 | 22.310 | 2.177 | 225,810 | 1,195,176 | 4.34× |
| A | 2 | 2 | 362,476 | 374,209 | +3.61% | 15/15 | 16.369 | 1.603 | 278,321 | 1,021,376 | 2.73× |
| A | 2 | 44 | 366,835 | 376,139 | +2.21% | 15/15 | 16.216 | 1.595 | 275,340 | 1,037,210 | 2.76× |
| A | 4 | 2 | 582,215 | 572,672 | -0.09% | 7/15 | 12.004 | 1.048 | 270,823 | 748,049 | 1.31× |
| A | 4 | 44 | 661,121 | 673,834 | +2.60% | 12/15 | 11.473 | 0.890 | 351,339 | 955,734 | 1.42× |
| B | 1 | 2 | 267,681 | 276,180 | +2.86% | 14/15 | 22.666 | 2.172 | 223,394 | 1,184,584 | 4.29× |
| B | 1 | 44 | 269,817 | 277,503 | +2.85% | 14/15 | 22.485 | 2.162 | 230,278 | 1,189,881 | 4.29× |
| B | 2 | 2 | 361,564 | 369,390 | +2.44% | 13/15 | 16.533 | 1.624 | 292,173 | 1,019,309 | 2.76× |
| B | 2 | 44 | 363,563 | 373,586 | +2.21% | 14/15 | 16.150 | 1.606 | 343,924 | 1,031,777 | 2.76× |
| B | 4 | 2 | 579,539 | 579,882 | +1.16% | 9/15 | 12.344 | 1.035 | 254,687 | 731,904 | 1.26× |
| B | 4 | 44 | 648,576 | 667,726 | +2.56% | 11/15 | 11.580 | 0.899 | 344,865 | 940,898 | 1.41× |

SQL won 153 of 180 pairs with a +2.58% median rate change. One and
two workers won 114 of 120. Four workers won 39 of 60. The measured
change covers the whole release, including code placement. The saved
builder time alone does not account for all of it.

### Allocation and row controls

Both seeds used 1,744 allocations and 24 unmaps with one worker,
and 1,773 allocations with four. The four-worker syscall counts were
87 and 90 including thread setup and synchronization. The standalone
update loops made no system calls. These controls measure independent
instrumented processes.

In 24 alternating pairs at 1,024 rows across CPUs 2 and 44 the mixed
prepared reply test took 1.05% longer, repeated point writes took
1.05% less time, and full prepared updates took 0.80% longer.
Reused projection took 2.75% less time while ordered first-row
projection took 3.14% longer. These separate controls do not justify
closing I16.

### Correctness controls

The constant-key test failed on the previous builder because it
returned no result after gathering valid coordinates. It now checks
the direct and grouped primary results against the independent
single-column builder, including duplicate, negative, signed zero
and signed-boundary values. Additional checks cover excessive span,
invalid coordinates, payload and key edits, a second-coordinate
change, a nonconstant append and transaction rollback.

The CLI differential ran 2,380 commands per release over 140 tables.
Five ID layouts (ordered, scattered, adjacent duplicates, shuffled,
and a gap), seven sizes from 7 to 128 rows and four origins included
both signed i32 boundaries. All 1,540 counts per release matched an
independent calculation before writes, after a second-key change and
append, and after rollback. Complete outputs were byte-identical.

All 254 tests passed in debug and again in release. The scoped
client compile-time check, physical node 0 placement, publication
faults and single-node Docker kill passed. Both frozen traces
recovered all nine tables and replies over the plain and shared-memory
connections. The mapped client consumed 4,047,926 and 4,048,076 bytes
respectively, reading just the 8-byte header from the socket each time.

The two-node virtual NUMA test passed active-member kill, promotion,
rejoin, failback and cold recovery with one Docker member per node.
Guest resets during open, staged and acknowledged changes recovered
the expected generations on new and reused slots. Five analytical
smoke queries completed without engine errors. These checks do not
qualify a physical multi-socket deployment.

### Duplicate baseline control

Ran another 576 checked processes. Compared the new executable to
the mean of two byte-identical prior copies within each triple.
Used all six orders four times per seed, placement and worker count.
The copy columns give median signed and absolute rate differences
between identical executables.

| Workers | First CPU | Triples | Copy difference | Absolute difference | Current change | Current wins |
|---|---|---:|---:|---:|---:|---:|
| 1 | 2 | 48 | +0.37% | 4.58% | +4.70% | 38 |
| 1 | 44 | 48 | -0.30% | 1.37% | +1.93% | 40 |
| 1 | Both | 96 | -0.10% | 1.96% | +2.46% | 78 |
| 4 | 2 | 48 | -0.32% | 22.05% | +4.44% | 30 |
| 4 | 44 | 48 | +0.41% | 6.27% | +5.14% | 35 |
| 4 | Both | 96 | +0.17% | 8.99% | +5.04% | 65 |

The one-worker improvement repeated on both CPU placements. Four
workers won 65 of 96 comparisons, but the absolute variation between
identical executables exceeded the median gain. In particular CPUs
2–5 had a 22.05% median absolute difference. Avoid treating 5.04%
as a stable four-worker effect size.

### Table-group controls

Reused the preceding isolated table driver, rotating each table to
the first position twice per seed and CPU. Prepared each table's
statements together, then timed execute_into. All 128 processes
checked the original result order and final warehouse image.

| Table | Prior µs | Current µs | Paired time change | Wins |
|---|---:|---:|---:|---:|
| STOCK | 582.93 | 580.17 | −1.54% | 41/64 |
| ITEM | 341.82 | 348.80 | +2.10% | 20/64 |
| ORDERS | 368.54 | 365.05 | −1.72% | 44/64 |
| DISTRICT | 97.03 | 92.41 | −3.33% | 45/64 |
| ORDER_LINE | 413.20 | 415.60 | 0.00% | 32/64 |
| CUSTOMER | 216.87 | 216.04 | +0.16% | 31/64 |
| HISTORY | 23.54 | 22.99 | −0.63% | 35/64 |
| WAREHOUSE | 82.35 | 77.84 | −6.88% | 46/64 |

All three groups using the new path improved in the paired median.
The smaller DISTRICT build penalty did not carry through to its whole
group. ITEM and WAREHOUSE have no constant-coordinate grid build. Their
opposite movements also caution against attributing every difference
to this algorithm.

### Same-process builder control

Compiled the prior and current grid sources into one optimized
diagnostic executable with the shared bucket implementation. After
checking each warehouse replay, round-tripped its final typed rows
through bincode and verified identical serialized bytes. Both builders
received the same allocated rows. Alternated first position over
128 pairs per index, six processes per seed and CPU (2 and 44).
Timed construction through return of the buckets, including fallback,
and checked distinct counts after stopping the timer. These are warm
repeated builds. The 3,072 pairs per index share 24 processes.

| Table and key | Prior µs | Current µs | Paired change | Wins |
|---|---:|---:|---:|---:|
| ORDERS district, warehouse | 31.280 | 18.436 | −41.00% | 3,072 |
| STOCK item, warehouse | 7.695 | 5.771 | −25.01% | 3,059 |
| DISTRICT ID, warehouse | 0.111 | 0.091 | −18.18% | 2,987 |
| ORDERS customer, district | 22.373 | 22.584 | +0.77% | 649 |
| ORDERS ID, district | 20.630 | 20.820 | +0.83% | 510 |
| ORDER_LINE order, district | 57.831 | 58.523 | +1.20% | 507 |
| CUSTOMER ID, district | 16.652 | 17.294 | +3.86% | 141 |

The constant cases benefited even on warm inputs. All true two-key
cases slowed in this control. Separate the primary-only branch from
the full-grid loop in a follow-up and compare both code orders.

### HISTORY append control

Started with the 100 HISTORY appends before running any other prepared
group. Replayed all eight groups and checked the final results. Rotated
8cd1d61, the scoped release, a byte-identical copy of that release and
the new release through all 24 orders per seed and CPU. All 384 runs
passed. The scoped version again took longer than 8cd1d61 (+2.74%,
30 wins in 96 pairs). The two copies differed by −0.43% signed and
3.50% absolute at the median. Current versus scoped took 0.93% less
time, winning 60/96. The earlier append penalty remains under review.

## Checked grid construction, 2026-12-28

The handwritten C reference validates its dense layout before using
offsets. SQL's first pass already validated each integer pair and found
both axis bounds, yet the histogram and scatter passes each repeated
two sign tests and two upper-bound comparisons per row. Disassembly of
the optimized trial confirmed that the new builder uses widened
subtraction, multiplication and addition with ordinary slice bounds
checks. It handles a constant second key separately. Probes from SQL
must still validate both axes. An excessive first coordinate could
otherwise alias the next row of the rectangle.

### Repeated construction on identical rows

Compared three implementations in one process. The first was 689621d.
The second reused validated coordinates. The third also moved the
constant case to an early return. Reversed the order of the three
entry points at link time and verified addresses with nm. Each process
checked the warehouse replay, then round-tripped the typed rows through
bincode and checked the serialized bytes. All variants used those same
allocations. Timed each build including fallback, checked cardinality
and dropped the result outside the timer.

Five processes per seed, CPU (2 or 44) and link order rotated through
all six call orders 20 times per index. Each percentage is a median
of 2,400 paired time changes against the first implementation. The
33,600 triples share 40 processes. Negative means faster.

| Key | Reuse, forward | Split, forward | Reuse, reverse | Split, reverse |
|---|---:|---:|---:|---:|
| CUSTOMER ID, district | −4.07% | −7.49% | −3.84% | −7.25% |
| ORDERS ID, district | −6.52% | −7.19% | −6.47% | −7.26% |
| ORDERS customer, district | −5.93% | −6.13% | −5.88% | −6.35% |
| ORDER_LINE order, district | −1.89% | −3.82% | −2.44% | −5.12% |
| ORDERS district, warehouse | −0.16% | +0.06% | 0.00% | +0.43% |
| STOCK item, warehouse | −3.81% | −13.19% | −3.80% | −12.99% |
| DISTRICT ID, warehouse | −10.00% | −20.00% | −0.99% | −10.00% |

The split version won on all four two-dimensional shapes in both
layouts. DISTRICT took only 80–100 ns, so timer granularity matters.
The constant ORDERS case gave up less than half a percent.

### Initial construction during execution

Two separate instrumented builds ran 12 alternating pairs per seed,
worker count (1 or 4) and starting CPU (2 or 44). All 192 runs
verified replies, final state and the same nine index cardinalities.
Times are independent medians. Changes and wins compare matched runs.

| Key or sum | Prior µs | Current µs | Time change | Wins |
|---|---:|---:|---:|---:|
| CUSTOMER ID | 45.633 | 44.821 | −1.47% | 66/96 |
| ORDERS ID | 40.508 | 34.666 | −5.64% | 76/96 |
| ORDERS customer | 46.956 | 46.214 | −1.39% | 60/96 |
| ORDER_LINE order | 194.274 | 193.277 | +0.03% | 48/96 |
| Three constant cases | 35.348 | 33.804 | −3.90% | 71/96 |
| All nine builds | 379.247 | 374.291 | −1.11% | 56/96 |

The largest first build, ORDER_LINE, was flat. The sum across concurrent
workers includes overlap. At four workers it changed by +0.01% on
CPUs 2–5 and −6.42% on CPUs 44–47. Use the release comparison below
for elapsed time.

### Prepared SQL and handwritten C

Compared the prior and current SQL releases and both C strategies on
the same two frozen 600-request traces. Clang 21.1.8 used -O3, native
architecture and tuning, full LTO and profiles from verified indexed
and scan runs for each seed. The reference checks exercised 1–16
workers, malformed inputs, a changed payment and address and undefined
behavior sanitizers. Rotated all four programs over 15 rounds per cell.
All 720 executions matched reads and nine final tables. SQL additionally
verified the complete reply stream.

Rates are requests per second on a resident in-process replay. Parsing,
binding and native compilation precede the SQL execution interval.
Execution includes starting and joining workers and producing results.
Socket transport and durable publication are separate. These are
internal workload rates and cannot be reported as tpmC. Columns give
independent medians except for paired changes and win counts. CPU is the
first allowed core. CPUs 2–5 span two L3 caches and 44–47 share one.
Both sets are on host node 0.

| Seed | Workers | CPU | Prior SQL | Current SQL | Change | Wins | Prep ms | Execute ms | Scan C | Indexed C | C / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 273,038 | 275,685 | +0.81% | 11/15 | 22.489 | 2.176 | 227,744 | 1,173,181 | 4.26× |
| A | 1 | 44 | 277,140 | 276,968 | -0.13% | 7/15 | 22.237 | 2.166 | 223,879 | 1,205,291 | 4.35× |
| A | 2 | 2 | 349,940 | 367,147 | +0.62% | 10/15 | 17.014 | 1.634 | 277,213 | 946,977 | 2.58× |
| A | 2 | 44 | 373,091 | 373,399 | +0.31% | 10/15 | 16.123 | 1.607 | 330,454 | 1,004,628 | 2.69× |
| A | 4 | 2 | 588,434 | 585,173 | -2.33% | 6/15 | 11.994 | 1.025 | 268,006 | 730,108 | 1.25× |
| A | 4 | 44 | 678,960 | 676,177 | +0.45% | 8/15 | 11.340 | 0.887 | 347,544 | 875,895 | 1.30× |
| B | 1 | 2 | 277,385 | 277,318 | +0.59% | 10/15 | 22.206 | 2.164 | 228,286 | 1,186,991 | 4.28× |
| B | 1 | 44 | 277,422 | 278,398 | +0.16% | 10/15 | 22.186 | 2.155 | 225,661 | 1,182,282 | 4.25× |
| B | 2 | 2 | 369,195 | 372,055 | +0.18% | 9/15 | 16.459 | 1.613 | 329,946 | 1,049,342 | 2.82× |
| B | 2 | 44 | 370,593 | 370,738 | -0.26% | 5/15 | 16.139 | 1.618 | 320,093 | 1,026,532 | 2.77× |
| B | 4 | 2 | 590,691 | 580,095 | -1.99% | 4/15 | 11.903 | 1.034 | 296,702 | 723,553 | 1.25× |
| B | 4 | 44 | 671,325 | 664,959 | +0.16% | 8/15 | 11.338 | 0.902 | 341,316 | 872,614 | 1.31× |

SQL won 98/180 matched pairs. The median rate change was +0.16%.
The four-worker runs on CPUs 2–5 lost 2.33% and 1.99%, while those
on CPUs 44–47 gained 0.45% and 0.16%. Small changes require a control
for timing variation.

### Release timing variation

In each triple, ran the current release and two byte-identical copies
of the prior release. The six orders ran four times per seed and CPU
set at one and four workers. All 576 replays passed. The two copy
columns are median signed and median absolute rate differences between
the copies. The current rate is compared to their within-triple mean.

| Workers | First CPU | Triples | Copy difference | Absolute difference | Current change | Current wins |
|---:|---|---:|---:|---:|---:|---:|
| 1 | 2 | 48 | +0.07% | 1.56% | +0.13% | 27 |
| 1 | 44 | 48 | -0.16% | 0.70% | +0.62% | 35 |
| 1 | Both | 96 | -0.10% | 0.92% | +0.59% | 62 |
| 4 | 2 | 48 | +2.87% | 12.01% | -1.36% | 23 |
| 4 | 44 | 48 | -0.19% | 3.97% | +1.08% | 26 |
| 4 | Both | 96 | +0.47% | 6.88% | +0.53% | 49 |

The four-worker deficit on CPUs 2–5 repeated in direction, but the
median absolute difference between identical copies there was 12.01%.
The interval of interest lasts about a millisecond. The observed
end-to-end change is too small to attribute to the grid work. The
warm same-process comparison provides the strongest evidence for
retaining the builder change.

### Isolated table groups

Timed each already prepared group on one worker, rotating the eight
table groups through each starting position twice per seed and CPU.
All 128 runs restored replies by statement ordinal and matched the
complete result stream, canonical reads and final state. Changes are
paired time differences, with 64 pairs per table.

| Table | Prior µs | Current µs | Time change | Wins |
|---|---:|---:|---:|---:|
| STOCK | 570.35 | 563.14 | -0.22% | 32/64 |
| ITEM | 350.34 | 338.03 | -2.55% | 49/64 |
| ORDERS | 368.18 | 357.92 | -1.42% | 45/64 |
| DISTRICT | 93.10 | 96.41 | +1.30% | 27/64 |
| ORDER_LINE | 407.74 | 402.71 | -0.59% | 35/64 |
| CUSTOMER | 210.00 | 210.53 | -1.52% | 36/64 |
| HISTORY | 23.22 | 23.20 | +3.55% | 22/64 |
| WAREHOUSE | 81.69 | 75.50 | -2.32% | 37/64 |

The HISTORY inserts made no two-key probes. Their paired time rose
3.55% despite similar independent medians. Keep the append investigation
open and use a separate control before attributing the shift.

### Execution costs and row controls

Instrumented separately on each seed, the single worker allocated
1,744 times and made 24 munmap calls. Four workers allocated 1,773
times and made 106 and 89 system calls, including thread setup and
synchronization. The independent update loops made no system calls.
The prepared projection with reused storage made two munmap calls
per 16 statements.

At 1,024 rows in 24 alternating pairs on CPUs 2 and 44, prepared
updates took 11.32% less time and full-table standalone updates took
6.84% less time. Prepared points took 2.13% longer and mixed replies
0.18% longer. Fresh and reused prepared projection took 8.42% and
8.83% longer. Ordered first-row selection moved −0.05%. The projection
query uses a range predicate, so the changed two-key builder cannot
explain those shifts through direct execution.

In a second diagnostic, used a runtime switch in a single executable
per version. Either ran the identical 1,024-row projection immediately
or followed the normal sequence of operations. Rotated all four
combinations through all 24 permutations on each CPU. Each measurement
used 16 statements with preparation excluded and checked every result.

| When | Buffers | Prior µs | Current µs | Paired time change | Wins |
|---|---|---:|---:|---:|---:|
| After earlier operations | Fresh | 743.08 | 741.41 | +0.34% | 21/48 |
| After earlier operations | Reused | 716.20 | 713.82 | −0.20% | 25/48 |
| First | Fresh | 1,186.59 | 1,220.33 | +2.02% | 14/48 |
| First | Reused | 700.85 | 721.29 | +1.21% | 13/48 |

Earlier work affected fresh-buffer time in both releases. Changing
the driver also changed the comparison even on the standard sequence.
The initial 8–9% loss did not recur in this driver, but it remains
measurable in the original one. I16 remains open.

### Correctness and durability checks

The new unit test first failed on the previous implementation with
six calls to the probe validator during a six-row build. The selected
builder made zero. It preserved checked probes for all twelve layouts
covering both signed extremes, direct and shuffled input, adjacent and
split duplicates, holes and adjacent out-of-range keys. A separate CLI
differential ran 4,300 commands per release across 200 tables. Both
produced byte-identical output, including 3,100 counts independently
checked against the model before and after edits and rollback.

All 255 debug and 255 release tests passed, along with the borrow
lifetime check, node 0 placement and publication fault tests. Two
unacknowledged readers held distinct versions across a primary kill.
Restart retained a committed key change and discarded 65 updates.
Both traces ran through the ordinary and mapped durable service,
checking every reply and all nine recovered tables.

The host Docker case used one physical NUMA node. SIGKILL preserved
acknowledged commits and discarded an open transaction. The two-node
case used one container per virtual NUMA node in the guest. Killing
the primary, promotion, rejoin, failback and cold recovery all passed.
Guest resets covered open writes, staged publication and acknowledged
commits on new and reused slots. A physical multi-socket run remains
outstanding. The five-query analytical smoke run completed without
engine errors, with a sum of medians of 10.048 ms. It used the small
local fixture and has no certified TPC-H score.

### Shared memory between client and service

On the two durable traces the existing Linux shared client received
an eight-byte response header for workloads of 186,686 and 187,329
bytes. After restart, reading all nine tables through the ordinary
socket needed 497 reads for each payload (4,047,926 and 4,048,076
bytes plus the header). Each mapped session read the header in one
call, consumed the same payload directly from the mapping and sent
an acknowledgement. These counts exclude descriptor negotiation.
The service retains a single copy into a private slot after successful
execution and any required publication. The client has read-only
access. No table pages or speculative writes enter the mapping.

Ran the [Rust client comparison](#in-place-rust-client-2026-12-28)
against this release on CPUs 2–3 and 44–45. Both clients used warmed
persistent connections, compared every byte and alternated order.
The regular client reused its receive buffer. The 3,020-byte control
stayed inline. All 96 pairs eligible for mapping favored shared memory.

| Bytes | Socket µs | Shared session µs | Paired time change | Shared wins |
|---:|---:|---:|---:|---:|
| 3,020 | 25.15 | 25.24 | -0.15% | 16/32 |
| 96,052 | 50.43 | 33.73 | -32.97% | 32/32 |
| 384,149 | 126.47 | 57.95 | -54.14% | 32/32 |
| 1,536,533 | 426.40 | 145.08 | -65.91% | 32/32 |

## Sorting on source columns, 2026-12-28

The release binds ORDER BY on columns absent from SELECT. For example,
the order-status request can use the order ID to find the latest order
while returning only the date, carrier and line count. In the prepared
native path the sorter reads source cells by physical offset. It keeps
positions until projection and never formats the omitted keys. A
materialized query keeps extra columns only through sorting and fetch.
The two paths share NULL comparison and tie handling.

### Unmodified warehouse comparison

Used the two frozen 600-request traces without changing their SQL,
reads or expected results. The reference is handwritten multi-threaded
C compiled by Clang 21.1.8 with -O3, native architecture and tuning,
full LTO, and profile feedback from checked scan and indexed runs. Both
seed builds passed the existing reference checks including 1–16 indexed
workers and ASan/UBSan. Reused those C executables unchanged when
rerunning the SQL comparison after fixing NULL tie handling.

Each cell rotates both C strategies, prior SQL (cab47a5) and current
SQL for 15 rounds. All 720 executions matched the canonical reads and
nine final tables. SQL additionally verified every formatted reply.
Parsing, binding and machine-code generation finish before the SQL
execution clock. It includes worker startup, execution, output and
join. Rates are in-process requests/s excluding transport, durability
and preparation. They are unsuitable for a published tpmC comparison.
The CPU column gives the first allowed CPU. Timings and rates use
independent medians. Changes compare matched SQL runs.

| Seed | Workers | CPU | Prior SQL | Current SQL | Change | Wins | Prep ms | Execute ms | Scan C | Indexed C | C / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 273,056 | 274,526 | +0.65% | 10/15 | 22.984 | 2.186 | 225,933 | 1,169,851 | 4.26× |
| A | 1 | 44 | 276,620 | 276,229 | -0.19% | 6/15 | 22.679 | 2.172 | 227,048 | 1,182,322 | 4.28× |
| A | 2 | 2 | 373,018 | 371,758 | +0.34% | 10/15 | 16.380 | 1.614 | 290,744 | 986,420 | 2.65× |
| A | 2 | 44 | 370,214 | 371,122 | +0.48% | 8/15 | 16.338 | 1.617 | 298,799 | 1,024,176 | 2.76× |
| A | 4 | 2 | 576,030 | 590,975 | +2.55% | 10/15 | 12.025 | 1.015 | 269,576 | 737,187 | 1.25× |
| A | 4 | 44 | 675,289 | 661,482 | -0.41% | 5/15 | 11.273 | 0.907 | 326,235 | 955,265 | 1.44× |
| B | 1 | 2 | 274,623 | 275,056 | +0.37% | 9/15 | 22.753 | 2.181 | 222,720 | 1,176,286 | 4.28× |
| B | 1 | 44 | 277,223 | 276,054 | -0.43% | 5/15 | 22.579 | 2.173 | 227,968 | 1,202,311 | 4.36× |
| B | 2 | 2 | 367,923 | 363,888 | -2.36% | 4/15 | 16.354 | 1.649 | 308,458 | 1,015,665 | 2.79× |
| B | 2 | 44 | 372,280 | 373,062 | -0.08% | 6/15 | 15.954 | 1.608 | 340,621 | 1,064,768 | 2.85× |
| B | 4 | 2 | 593,670 | 644,073 | +1.41% | 8/15 | 11.799 | 0.932 | 279,251 | 727,532 | 1.13× |
| B | 4 | 44 | 677,228 | 672,838 | -2.46% | 5/15 | 11.157 | 0.892 | 361,088 | 954,428 | 1.42× |

The median change over 180 pairs was −0.05%, with 86 wins. Four
workers improved on CPUs 2–5 and lost 0.41–2.46% on CPUs 44–47.
The same-cache placement still gave the highest median SQL rates.

### Costs and focused controls

Counting and tracing ran in separate processes. Each seed allocated
1,744 times and made 24 munmap calls at one worker. Four workers used
1,773 allocations and 91 or 89 system calls including thread startup.
The standalone update loops made zero system calls.

At 1,024 rows, 24 pairs split across CPUs 2 and 44 showed 10.18% lower
time for fresh prepared projection and 9.42% lower time with reused
buffers. Both won all 24 pairs. Prepared ordered first-row time rose
2.04% (2/24 wins). The separate count and typed text controls rose
5.21% and 4.16%. Single-statement text reply time rose 0.15%. Previous
driver changes shifted projection time substantially. I16 remains
open. These controls use the original projected sort keys.

### Source-key correctness

On the old release the direct regression could not prepare the
statement. The unfiltered, joined and grouped paths rejected valid
keys, and an invalid owner was accepted when its leaf matched an
output alias. Reproduce the new cases with the two test targets.

```sh
cargo test --locked --lib --test hidden_order hidden_order
```

The nine checks cover the first-row shortcut after a key edit, all
16 output slots in use, reply limits, aliases, ordinals, quoted names,
qualification, grouping, windows, join pruning, DISTINCT, compound
scope, constants and ties. Additional checks compare typed and text
results in debug and release modes. The [Oracle SELECT reference](https://docs.oracle.com/en/database/oracle/oracle-database/19/sqlrf/SELECT.html)
defines a tie by the final sort key. The comparison distinguishes a
missing value from text that happens to display as NULL.

For the independent model, used seed 1352 to shuffle ten tables of 1
to 512 rows. Included duplicate, negative, NULL and adjacent wide
integer keys. Crossed filtered and unfiltered queries with both
directions, both NULL placements, one or two keys and five fetch
variants. Each binary matched 800 expected result sets and 15,339
ordered labels. The two CLI transcripts matched byte for byte.
A separate prior/current differential over 200 tables also matched
3,100 modeled grid counts, including writes and rollback.

### Warehouse variants with hidden keys

Kept each original request and all writes, and removed the first
output field from each ordered SELECT. These variants check correctness
and reply size separately from the original C comparison. In the
expected data, removed that field from each corresponding header,
formatted data row and canonical read using the original field count.
The expected initial and final states stayed unchanged.

| Seed | SQL statements | Ordered SELECTs | Rows affected by the projection change | Original reply bytes | New reply bytes | Saved bytes |
|---|---:|---:|---:|---:|---:|---:|
| A | 4,851 | 251 | 406 | 186,687 | 176,732 | 9,955 |
| B | 4,852 | 252 | 412 | 187,330 | 177,229 | 10,101 |

Size includes the final CLI newline. Both variants passed strict
preparation at one, two and four workers. The mapped service then
delivered the same bytes, with a single eight-byte socket header per
batch. After killing the primary, both ordinary and mapped reads
verified all nine recovered tables. Compared the exported results with
the independent reduced replies and the unchanged table snapshots.

### Release controls

All 264 debug and 264 release tests passed, plus the separate lifetime,
NUMA placement and publication fault checks. The unchanged traces passed
ordinary and mapped service replay, primary kill and recovery of all
nine tables. The one-node Docker case retained committed data and
discarded an open transaction. The two-node case used one container per
virtual NUMA node, with successful promotion, rejoin, failback and cold
restart. Host testing was limited to physical node 0. Guest resets
covered open writes, staging and acknowledged commits on both new and
reused slots. Five small analytical queries completed without engine
errors with a sum of medians of 8.293 ms. This is a smoke check.

For the timing control, repeated each seed and placement in all six
orders of current SQL and two byte-identical copies of the prior SQL.
Each order ran four times. Copy differences are the signed and absolute
median paired rate differences. The new rate is compared with the mean
of the two controls within the same triple.

| Workers | First CPU | Triples | Copy difference | Absolute difference | Current change | Current wins |
|---:|---|---:|---:|---:|---:|---:|
| 1 | 2 | 48 | +0.29% | 0.95% | -0.39% | 17 |
| 1 | 44 | 48 | +0.12% | 0.52% | +0.01% | 25 |
| 1 | Both | 96 | +0.15% | 0.68% | -0.16% | 42 |
| 4 | 2 | 48 | +0.00% | 4.15% | -1.03% | 20 |
| 4 | 44 | 48 | -0.52% | 3.35% | +1.70% | 29 |
| 4 | Both | 96 | -0.38% | 3.61% | +0.09% | 49 |

All 576 control runs passed. Current versus the mean control changed
−0.16% on one worker and +0.09% on four. The four-worker direction
by placement reversed compared with the main comparison. These data
support no overall speedup or slowdown.

### In-place client recheck

Used the existing two-connection [Rust client test](#in-place-rust-client-2026-12-28)
on CPUs 2–3 and 44–45. The 3,020-byte result was inline. All 96
eligible mapped pairs beat the reusable socket client.

| Bytes | Socket µs | Shared session µs | Paired time change | Shared wins |
|---:|---:|---:|---:|---:|
| 3,020 | 24.94 | 25.28 | +2.47% | 5/32 |
| 96,052 | 49.60 | 34.17 | -31.22% | 32/32 |
| 384,149 | 124.88 | 57.92 | -53.71% | 32/32 |
| 1,536,533 | 421.38 | 145.47 | -65.57% | 32/32 |

## Durable compound queries, 2026-12-28

Use this corrected build in place of 08b8e8f. Restoring the original
Compound fields preserves the catalog containing the prior release's
UNION view and synonym. New paging options live in a separate result
stage. On the same private storage, SIGKILL and reopen verified the
common views in both directions between cab47a5 and the corrected
version. The corrected version also reopened its own OFFSET and WITH
TIES views. Upgrade all readers before storing new result stages.

### Prepared warehouse retest

The [19 SQL shapes and counts](tests/benchmark/tpcc/warehouse-sql.md)
cover 600 requests per trace. Reused the same checked Clang 21.1.8
executables, tables and expected outputs as in the
[unmodified comparison](#unmodified-warehouse-comparison). The prior
SQL executable is cab47a5. All 720 runs matched every canonical read
and final table. Both SQL executables also matched the formatted
replies. Throughput counts in-process requests/s. Prepare and execute
times are medians for a complete trace. Only execute time contributes
to the rates. The CPU column is the first CPU of a contiguous set.

| Seed | Workers | CPU | Prior SQL | Current SQL | Change | Wins | Prep ms | Execute ms | Scan C | Indexed C | C / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 271,568 | 274,888 | +1.28% | 12/15 | 22.656 | 2.183 | 223,033 | 1,168,909 | 4.25× |
| A | 1 | 44 | 273,685 | 277,705 | +1.25% | 12/15 | 22.462 | 2.161 | 227,528 | 1,187,099 | 4.27× |
| A | 2 | 2 | 368,485 | 371,701 | +2.47% | 12/15 | 16.526 | 1.614 | 296,944 | 999,339 | 2.69× |
| A | 2 | 44 | 370,459 | 378,452 | +2.13% | 15/15 | 16.171 | 1.585 | 322,200 | 989,545 | 2.61× |
| A | 4 | 2 | 591,719 | 584,204 | -0.90% | 7/15 | 11.836 | 1.027 | 268,469 | 742,420 | 1.27× |
| A | 4 | 44 | 675,903 | 676,484 | +0.16% | 8/15 | 11.228 | 0.887 | 342,815 | 962,060 | 1.42× |
| B | 1 | 2 | 274,610 | 273,886 | -0.30% | 6/15 | 22.409 | 2.191 | 212,458 | 1,171,081 | 4.28× |
| B | 1 | 44 | 279,102 | 278,847 | +0.17% | 8/15 | 22.044 | 2.152 | 233,747 | 1,218,945 | 4.37× |
| B | 2 | 2 | 374,593 | 374,207 | -0.71% | 5/15 | 15.846 | 1.603 | 334,223 | 1,071,469 | 2.86× |
| B | 2 | 44 | 374,020 | 376,016 | -0.01% | 7/15 | 15.803 | 1.596 | 348,645 | 1,073,255 | 2.85× |
| B | 4 | 2 | 590,302 | 589,686 | -0.17% | 7/15 | 11.606 | 1.017 | 281,064 | 733,185 | 1.24× |
| B | 4 | 44 | 675,241 | 665,893 | -0.13% | 7/15 | 11.141 | 0.901 | 358,051 | 945,802 | 1.42× |

The paired median was +0.61% with 106 wins in 180 pairs. Results
varied by seed and placement. Treat throughput as essentially unchanged.
Indexed C led by 1.42× on both four-worker traces on CPUs 44–47.
The scan-only C version trailed prepared SQL on all 12 placements.
These traces follow the local generator's five grouped request types
and simplified stock check. They do not measure official tpmC or
durable transactions per second.

### Recovery checks

All 266 debug and 266 optimized tests passed. The supplemental NUMA
placement and publication fault tests passed separately. Each build
matched 800 independently sorted results containing 15,339 labels.
Both the prior and corrected releases matched 3,100 count queries.
Killing the only Docker member on physical node 0 preserved committed
work and discarded the open transaction. A guest with two virtual
NUMA nodes ran one container per node. It passed promotion, rejoin,
failback and cold recovery. Physical multi-socket testing remains open.

The guest reset series passed at open, staged and acknowledged writes
on both new and reused slots. Ordinary and mapped recovery matched all
nine tables on both traces. The 503 narrower ordered reads passed
again at one, two and four workers. All 96 eligible mapped client
pairs won against a reused socket buffer. At 96,052, 384,149 and
1,536,533 bytes median paired times fell 30.35%, 53.69% and 65.44%.
The five analytical smoke queries completed without engine errors in
8.405 ms summed medians.

### Execution allocation check

Separate allocator and syscall probes counted 1,744 allocations and
24 munmap calls per one-worker trace. Four workers made 1,773 allocations
and 89 system calls on each trace including thread setup and teardown.
The 1,024-row update loops made no system calls. For 16 projections
of 1,024 rows each, using empty reply buffers requested 1,526,666
allocation bytes. Reusing the buffers requested 872 bytes in eight
allocations with no reallocations. Both executions made two munmap
calls. The counts exclude the initial fill in the reuse case and the
subsequent conversion to owned strings.

## Standard cursor declarations, 2026-12-28

This retest compares f7352eb with the release that accepts
`CURSOR q IS SELECT ...`. Neither warehouse trace contains a PL/SQL
declaration, so these measurements check the rest of the release.
The [19 SQL shapes](tests/benchmark/tpcc/warehouse-sql.md), two frozen
datasets, Clang binaries, validation and execution boundaries match
the preceding comparison. All 720 executions passed. Each rate is the
median in-process requests/s for 15 rounds. The timing columns are
medians for the full 600 requests. Change and wins use individually
paired executions, so the change can differ from a ratio of medians.

| Seed | Workers | CPU | Prior SQL | Current SQL | Change | Wins | Prep ms | Execute ms | Scan C | Indexed C | C / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 272,909 | 271,318 | -1.46% | 3/15 | 22.532 | 2.211 | 225,747 | 1,178,666 | 4.34× |
| A | 1 | 44 | 277,729 | 273,937 | -1.35% | 2/15 | 22.376 | 2.190 | 226,223 | 1,196,709 | 4.37× |
| A | 2 | 2 | 381,027 | 371,919 | -2.74% | 3/15 | 16.092 | 1.613 | 290,824 | 1,004,808 | 2.70× |
| A | 2 | 44 | 381,503 | 373,172 | -1.82% | 2/15 | 15.956 | 1.608 | 287,475 | 1,022,652 | 2.74× |
| A | 4 | 2 | 590,722 | 588,534 | -0.75% | 6/15 | 11.815 | 1.019 | 273,823 | 756,777 | 1.29× |
| A | 4 | 44 | 675,791 | 665,258 | -1.12% | 6/15 | 11.210 | 0.902 | 309,935 | 960,487 | 1.44× |
| B | 1 | 2 | 275,981 | 276,336 | +0.76% | 10/15 | 22.479 | 2.171 | 236,785 | 1,181,130 | 4.27× |
| B | 1 | 44 | 280,559 | 279,319 | -0.13% | 7/15 | 22.022 | 2.148 | 224,760 | 1,211,698 | 4.34× |
| B | 2 | 2 | 374,185 | 372,845 | -0.48% | 7/15 | 16.473 | 1.609 | 312,318 | 1,012,708 | 2.72× |
| B | 2 | 44 | 375,593 | 373,354 | +0.18% | 8/15 | 16.275 | 1.607 | 312,677 | 1,029,933 | 2.76× |
| B | 4 | 2 | 626,951 | 581,369 | 0.00% | 7/15 | 12.112 | 1.032 | 275,753 | 694,861 | 1.20× |
| B | 4 | 44 | 678,347 | 678,263 | -1.37% | 6/15 | 11.401 | 0.885 | 338,838 | 928,887 | 1.37× |

The paired median was −0.89%, with 67 wins in 180 pairs. On CPUs
44–47 indexed C led by 1.44× and 1.37×. The scan strategy trailed SQL
in all 12 cases. The declaration fix does not close the indexed C gap.

### Timing controls

Compared the current release with two byte-identical copies of the
prior runner. For each seed, CPU placement and worker count, each
of the six possible orderings ran twice. The copy columns compare
the two prior copies. The current change compares the new rate to the
mean of the two prior rates within each triple.

| Workers | First CPU | Triples | Copy difference | Absolute difference | Current change | Current wins |
|---:|---|---:|---:|---:|---:|---:|
| 1 | 2 | 24 | -0.31% | 0.87% | -0.88% | 4 |
| 1 | 44 | 24 | -0.11% | 0.50% | -0.97% | 3 |
| 1 | Both | 48 | -0.12% | 0.76% | -0.93% | 7 |
| 2 | 2 | 24 | -0.56% | 1.49% | -0.25% | 7 |
| 2 | 44 | 24 | -0.09% | 0.86% | -0.30% | 10 |
| 2 | Both | 48 | -0.17% | 1.09% | -0.30% | 17 |
| 4 | 2 | 24 | +1.77% | 4.44% | +0.06% | 12 |
| 4 | 44 | 24 | +0.09% | 1.81% | -0.71% | 11 |
| 4 | Both | 48 | +0.43% | 2.75% | -0.47% | 23 |

All 432 control executions passed. The one-worker median was −0.93%
and the new release won only seven of 48 triples. Both CPU placements
showed the same direction. I34 tracks this small regression. For two
and four workers the observed differences were smaller than the
median absolute difference between identical copies.

All 269 debug and 269 release tests passed. The separate placement,
publication, ordinary and shared client checks, single-node container
kill, virtual two-node failover and guest reset series passed on the
same release binary. The stored procedure test also killed the server
after one committed and one uncommitted cursor-driven update. It
recovered exactly the committed rows and successfully ran and rolled
back another invocation.

## Borrowed prepared reads, 2026-12-28

The C point lookup reaches a projected field through a checked row
position. The SQL worker was copying its entire plan before inspecting
that row. Now the native worker borrows the next plan, including
its projected offsets, mutable predicate and optional ordering. It
destroys the completed entry in place before the next statement.
The projection still reads the current table version, rechecks the
WHERE clause and writes to the existing reply buffer.

### Copy measurements

Wrapped memcpy, memmove and memset at link time in a separate release
cost runner. Atomic counters cover the prepared execution interval,
including cleanup. These figures exclude compiler-inlined moves and
do not measure all memory traffic. The figures below count memcpy
only. The ordinary timed executable has no copy counters.

| Seed | Workers | Prior calls | Current calls | Prior bytes | Current bytes | Bytes saved |
|---|---:|---:|---:|---:|---:|---:|
| A | 1 | 30,058 | 22,605 | 2,970,266 | 1,145,138 | 1,825,128 |
| A | 4 | 30,067 | 22,614 | 2,973,098 | 1,147,970 | 1,825,128 |
| B | 1 | 30,083 | 22,627 | 2,971,050 | 1,145,194 | 1,825,856 |
| B | 4 | 30,092 | 22,636 | 2,973,882 | 1,148,026 | 1,825,856 |

The 408-byte bucket had one copy per SELECT, 2,551 or 2,552 before
the change. The total call difference equals those copies plus two
160-byte copies for each SELECT outside the 100 packed counts. The
batch read helper's stack reservation fell from 592 to 192 bytes.
The 1,024-row dense and grouped count controls fell from 13,296 to
1,648 visible copy bytes for 16 queries. The update-only control
remained at 10,152 bytes.

### Same workload, same prepared interval

The [19 SQL shapes](tests/benchmark/tpcc/warehouse-sql.md) cover 600
local TPC-C-style requests on each of two fixed datasets. Prior SQL
is 9650a8c. The same two Clang 21.1.8 reference executables use -O3,
native tuning, full LTO and profile feedback. Each series rotates
prior SQL, current SQL, scan C and indexed C for 15 rounds.
All 720 executions matched canonical reads and nine final tables.
SQL also matched all formatted replies.

Rates count in-memory requests/s, including worker launch and join.
Prepare and execute are separate medians in ms for all 600 requests.
Only execution contributes to throughput. C projects typed results
and serializes them after timing. SQL writes the formatted replies
inside execution. C does not implement SQL rollback or general
constraints. Neither timed path includes transport or durable commit.
The CPU column is the first CPU in each contiguous placement.

| Seed | Workers | CPU | Prior SQL | Current SQL | Change | Wins | Prep ms | Execute ms | Scan C | Indexed C | C / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 273,274 | 277,857 | +1.76% | 11/15 | 22.831 | 2.159 | 223,908 | 1,146,489 | 4.13× |
| A | 1 | 44 | 277,089 | 279,968 | +0.77% | 14/15 | 22.609 | 2.143 | 227,777 | 1,187,265 | 4.24× |
| A | 2 | 2 | 376,303 | 377,554 | +1.23% | 10/15 | 16.729 | 1.589 | 298,931 | 1,025,965 | 2.72× |
| A | 2 | 44 | 376,706 | 378,135 | +0.36% | 9/15 | 16.362 | 1.587 | 305,632 | 1,040,819 | 2.75× |
| A | 4 | 2 | 587,265 | 588,066 | +2.00% | 8/15 | 12.276 | 1.020 | 277,979 | 734,518 | 1.25× |
| A | 4 | 44 | 663,813 | 682,025 | +2.61% | 12/15 | 11.553 | 0.880 | 304,234 | 914,771 | 1.34× |
| B | 1 | 2 | 274,512 | 278,465 | +1.81% | 12/15 | 22.816 | 2.155 | 224,315 | 1,174,715 | 4.22× |
| B | 1 | 44 | 276,339 | 280,410 | +1.23% | 14/15 | 22.609 | 2.140 | 231,965 | 1,185,855 | 4.23× |
| B | 2 | 2 | 365,892 | 368,999 | +1.12% | 8/15 | 16.708 | 1.626 | 302,679 | 973,163 | 2.64× |
| B | 2 | 44 | 369,193 | 376,372 | +1.54% | 13/15 | 16.308 | 1.594 | 329,461 | 1,065,333 | 2.83× |
| B | 4 | 2 | 572,411 | 563,465 | -2.69% | 5/15 | 13.065 | 1.065 | 279,463 | 729,818 | 1.30× |
| B | 4 | 44 | 672,996 | 675,966 | +1.20% | 11/15 | 11.535 | 0.888 | 353,476 | 941,255 | 1.39× |

The paired throughput change was +1.16%, with 127 wins in 180 pairs.
On CPUs 44–47, four workers reached 682,025 and 675,966 requests/s.
Indexed C led by 1.34× and 1.39×. The scan version trailed prepared
SQL on all 12 placements. Seed B on CPUs 2–5 had a −2.69% paired change.

### Table groups

Ran all eight groups on one worker with each group first twice at
each placement and seed. The 128 executions reconstructed reply order
and matched all replies, reads and final state. The table shows
median time per group and paired changes over 64 pairs per table.

| Table | Prior µs | Current µs | Time change | Wins |
|---|---:|---:|---:|---:|
| STOCK | 542.80 | 531.16 | -2.27% | 47/64 |
| ITEM | 333.80 | 330.42 | -1.07% | 44/64 |
| ORDERS | 356.10 | 356.32 | +0.37% | 29/64 |
| DISTRICT | 92.47 | 89.55 | -2.05% | 51/64 |
| ORDER_LINE | 399.38 | 396.73 | -0.63% | 43/64 |
| CUSTOMER | 203.86 | 202.52 | +0.37% | 29/64 |
| HISTORY | 22.38 | 23.09 | +2.72% | 16/64 |
| WAREHOUSE | 73.88 | 74.32 | +0.92% | 26/64 |

The STOCK and ITEM groups contain 2,000 point reads in total.
HISTORY contains only inserts. Its paired time rose 2.72% although
it bypasses the changed read operation. This remains open.

### Recovery and local client

All 270 debug and 270 optimized tests passed. The separate NUMA and
publication fault checks passed too. Both builds matched 800 ordered
result sets, including 15,339 labels, and both releases matched 3,100
expected count queries across 200 tables. Reopened earlier catalogs
and checked committed and uncommitted cursor updates after SIGKILL.

Both original warehouse traces passed the ordinary and mapped client
recovery checks. The narrower 503 ordered SELECTs passed with one,
two and four workers. Recovery matched all nine tables. Docker tests
verified open-transaction loss and committed-state recovery on physical
node 0, then promotion, rejoin, failback and cold recovery in a guest
with one container per virtual NUMA node. Guest resets covered open,
staged and acknowledged work on new and reused slots.

The existing client timing test compared a reused socket buffer and a
shared connection on two CPU pairs. The smallest reply stayed inline.

| Bytes | Socket µs | Shared session µs | Paired time change | Shared wins |
|---:|---:|---:|---:|---:|
| 3,020 | 24.72 | 25.06 | +1.30% | 8/32 |
| 96,052 | 50.39 | 34.45 | -31.30% | 32/32 |
| 384,149 | 123.72 | 57.42 | -53.49% | 32/32 |
| 1,536,533 | 419.13 | 145.02 | -65.44% | 32/32 |

### Controls for timing variation

Used both seeds and all placements with every permutation of two
identical copies of 9650a8c and the new runner. Each order ran twice.
All 432 executions passed. Changes compare current throughput with
the mean of both prior rates in each triple. The copy columns compare
the identical controls to one another.

| Workers | First CPU | Triples | Copy difference | Absolute difference | Current change | Current wins |
|---:|---|---:|---:|---:|---:|---:|
| 1 | 2 | 24 | -0.44% | 0.95% | +1.81% | 24 |
| 1 | 44 | 24 | -0.89% | 0.99% | +1.61% | 24 |
| 1 | Both | 48 | -0.65% | 0.99% | +1.69% | 48 |
| 2 | 2 | 24 | -0.93% | 1.97% | +1.50% | 16 |
| 2 | 44 | 24 | -0.32% | 0.60% | +0.98% | 19 |
| 2 | Both | 48 | -0.40% | 1.50% | +1.14% | 35 |
| 4 | 2 | 24 | +0.38% | 7.91% | -2.52% | 8 |
| 4 | 44 | 24 | -0.13% | 1.76% | +1.66% | 16 |
| 4 | Both | 48 | +0.23% | 2.35% | +0.31% | 24 |

One worker won all 48 triples, a paired median gain of 1.69%.
The four-worker median gain of 0.31% was below the 2.35% median
absolute difference between identical controls. For seed B on
CPUs 2–5 the change was −3.79% with only 3/12 wins and 5.01%
absolute copy variation. This placement showed the same direction
in the main comparison. The evidence supports a repeatable gain on
one worker and leaves the overall four-worker effect uncertain.

### Allocation, syscall and focused controls

Each trace still made 1,744 allocation requests and 24 munmap calls
at one worker. Four workers made 1,773 requests and 90 or 89 system
calls including thread startup. The 1,024-row count, projection and
ordinary update loops had no system calls. The two prepared projection
cases had two munmap calls each. Five analytical smoke queries
completed without engine errors in 8.089 ms summed medians.

Replayed the unmetered 1,024-row controls in both orders for 24 pairs
across CPUs 2 and 44. Lower time is better. The mixed reply fixture
only performs INSERT and UPDATE. It slowed down in every pair.
Formatting already materialized rows also slowed, even as projecting
and formatting together became faster. These results do not isolate
a cause for those changes.

| Control | Prior µs | Current µs | Paired time change | Wins |
|---|---:|---:|---:|---:|
| prepared_points | 249.46 | 250.64 | +0.41% | 12/24 |
| prepared_replies | 1704.99 | 1732.21 | +1.63% | 0/24 |
| prepared_dense | 16.46 | 16.40 | -1.06% | 14/24 |
| prepared_groups | 23.80 | 23.52 | -1.30% | 16/24 |
| count | 1340.55 | 1340.60 | -0.08% | 13/24 |
| project | 3969.54 | 3908.38 | -1.35% | 22/24 |
| format | 562.03 | 641.87 | +12.80% | 3/24 |
| text | 7131.35 | 6365.82 | -10.92% | 24/24 |
| single_text | 2208.41 | 2178.88 | -1.44% | 21/24 |
| prepared_project | 793.18 | 784.25 | -0.79% | 15/24 |
| prepared_reuse | 767.71 | 779.02 | +1.12% | 8/24 |
| materialize | 20.60 | 21.00 | +0.16% | 11/24 |
| prepared_first | 492.05 | 495.65 | +0.84% | 7/24 |
| prepared_update | 616.61 | 615.90 | -0.22% | 14/24 |
| update_none | 1280.97 | 1284.61 | +0.26% | 9/24 |
| update_all | 2981.05 | 2983.60 | -0.04% | 12/24 |
| update_one | 208.93 | 212.24 | +2.35% | 4/24 |
| update_key | 198.16 | 196.28 | -0.84% | 20/24 |

### One-worker comparison across three releases

Rotated all six orders of f7352eb (before the cursor fix), 9650a8c
(cursor fix), and the borrowed reads build four times on both seeds
and both CPU placements. All 288 runs verified. At the median of
96 triples the cursor build was 0.21% behind f7352eb. Borrowing
plans was 1.55% ahead of the cursor build (88/96 wins) and 1.21%
ahead of f7352eb (83/96 wins). Versus f7352eb, CPU 2 gained 1.17%
and CPU 44 gained 1.26%. This restores the one-worker throughput
target under I34. The original variation remains unexplained.

### Four workers and shared L3 placement

Used the same eight physical cores in two arrangements. The first
used two groups of four, each sharing an L3 cache. The second used
two groups of four, each spanning the same two L3 caches. For CPUs
4–11, compare 4–7 and 8–11 against 4,5,8,9 and 6,7,10,11. Repeat
with the same pattern on 40–47. Verified L3 IDs in sysfs and used
one hardware thread per core. These are CPU masks, without exclusive
CPU reservations or fixed lane-to-core assignments.

For both seeds, rotate prior SQL, current SQL and indexed C in all
six orders twice per mask. All 576 executions matched. Each data
point averages the two placements for a configuration within a seed
and round. The rates below are the medians of those 24 averages,
in requests/s. The change is the median of the paired rate ratios.

| Cores | Runner | Shared L3 | Split L3 | Shared gain | Shared wins |
|---|---|---:|---:|---:|---:|
| 4–11 | Prior SQL | 662,131 | 596,618 | +9.22% | 24/24 |
| 4–11 | Current SQL | 670,527 | 593,015 | +12.84% | 21/24 |
| 4–11 | Indexed C | 931,851 | 736,461 | +26.79% | 24/24 |
| 40–47 | Prior SQL | 678,261 | 615,195 | +9.81% | 24/24 |
| 40–47 | Current SQL | 681,929 | 607,156 | +12.13% | 24/24 |
| 40–47 | Indexed C | 912,618 | 718,015 | +29.30% | 24/24 |

This favors placing four workers on distinct cores that share L3
on this host. SQL's gain from changing placement exceeds the gain
from changing plan ownership. Both are separate comparisons. The
worker placement policy is unchanged. The experiment does not explain
the entire difference between the two SQL binaries on CPUs 2–5.

## Indexed C stock counts, 2026-12-28

[SQL 19](tests/benchmark/tpcc/warehouse-sql.md#sql-19) asks for a
strict count below a threshold. In this single-warehouse fixture,
only New Order changes quantities. Indexed C now builds counts once
after that phase. The timed interval includes the build, all workers,
the requests, barriers and joins. The scan control still visits every
stock row per count. Both use Clang 21.1.8, -O3, native tuning, full
LTO and profile feedback from verified four-worker runs of both modes.

The old and new indexed fixture executables read the same requests
and initial tables as prepared SQL at 27841ef. Each rotation verifies
canonical reads and all final tables. SQL additionally formats replies
inside execution and checks their exact bytes afterward. C retains
typed results and serializes after timing. It knows the fixture layout
and has no general constraint or undo machinery. This measures 600
requests across five ordered phases in RAM. It excludes durable
publication and client I/O and is not an official tpmC result.

Medians of 15 rotations per cell, 720 executions in total. CPU is
the first CPU of a contiguous mask. Rates are requests/s. Change
and wins compare paired indexed C runs. The four times in ms are
preparation and execution separately. SQL preparation includes
parsing, binding and generating native code for every statement.

| Seed | Workers | CPU | Prior C | Indexed C | Change | Wins | C prep | C exec | SQL prep | SQL exec | Scan C | Prepared SQL | C/SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 1,176,482 | 1,375,188 | +16.76% | 15/15 | 0.027 | 0.436 | 22.833 | 2.164 | 224,509 | 277,280 | 4.96× |
| A | 1 | 44 | 1,188,554 | 1,365,592 | +15.50% | 15/15 | 0.029 | 0.439 | 22.469 | 2.134 | 229,131 | 281,214 | 4.86× |
| A | 2 | 2 | 1,026,329 | 1,115,080 | +6.84% | 14/15 | 0.028 | 0.538 | 16.609 | 1.591 | 320,764 | 377,131 | 2.96× |
| A | 2 | 44 | 1,021,395 | 1,073,464 | +5.36% | 11/15 | 0.027 | 0.559 | 16.415 | 1.582 | 324,118 | 379,316 | 2.83× |
| A | 4 | 2 | 718,618 | 771,340 | +7.05% | 14/15 | 0.028 | 0.778 | 12.062 | 1.016 | 268,068 | 590,719 | 1.31× |
| A | 4 | 44 | 942,898 | 993,782 | +5.99% | 12/15 | 0.028 | 0.604 | 11.519 | 0.894 | 328,364 | 671,420 | 1.48× |
| B | 1 | 2 | 1,179,169 | 1,349,953 | +15.07% | 15/15 | 0.028 | 0.444 | 22.836 | 2.175 | 225,975 | 275,879 | 4.89× |
| B | 1 | 44 | 1,198,547 | 1,375,440 | +14.96% | 15/15 | 0.030 | 0.436 | 22.600 | 2.146 | 230,679 | 279,644 | 4.92× |
| B | 2 | 2 | 1,032,255 | 1,105,487 | +7.92% | 13/15 | 0.028 | 0.543 | 16.644 | 1.596 | 326,479 | 375,855 | 2.94× |
| B | 2 | 44 | 1,020,731 | 1,080,943 | +7.46% | 13/15 | 0.029 | 0.555 | 16.423 | 1.609 | 351,425 | 372,985 | 2.90× |
| B | 4 | 2 | 736,913 | 769,319 | +5.68% | 12/15 | 0.027 | 0.780 | 12.166 | 1.039 | 281,947 | 577,453 | 1.33× |
| B | 4 | 44 | 900,721 | 976,173 | +3.58% | 11/15 | 0.028 | 0.615 | 11.771 | 0.888 | 358,024 | 675,342 | 1.45× |

Indexed C gained 15.97%, 7.23% and 5.83% at 1, 2 and 4 workers
(60, 51 and 49 wins out of 60). For this short workload C was
fastest with one worker. SQL was fastest with four. An additional
576 runs rotated both C versions and prepared SQL in all six orders
on the balanced [L3 masks](#four-workers-and-shared-l3-placement).
The C change gained 5.35% on shared L3 (73/96) and 5.70% across
caches (79/96). Shared-L3 SQL reached 674,635 and 677,412 requests/s
for the two core groups.

Separate visit counters recorded 100,000 → 1,000 post-order stock
visits at 1, 4 and 16 workers on both seeds. With phase timestamps
in a separate native full-LTO build, Stock Level took 112.56 → 43.47,
84.72 → 49.05 and 99.42 → 63.97 µs respectively at 1, 2 and 4 workers
(24 samples per version and worker count). The new build cost falls
in Payment, which took 13.50 → 15.62, 14.45 → 18.59 and 15.32 → 13.73 µs.
The complete execution measurements above include both phases.
A separate SQL trace still showed 100 packed scans of 1,000 values
on each seed. Any SQL adaptation must respect live table versions,
arbitrary numeric thresholds and NULLs.

## Native SQL range counts, 2026-12-28

[Stock Level](tests/benchmark/tpcc/warehouse-sql.md#sql-19) used to
scan 100,000 packed values in 100 generated SSE2 loops. Both traces
now build one projection of the 1,000 post-update quantities and use
100 native range lookups. With 1,000 doubles the former projection
occupied 8,000 payload bytes. The new prefix table uses 1,028 bytes.
The 256 integer bins are centered on the group's first value, without
relying on the fixture's particular thresholds. Each bucket holds a
count below a cutoff. The JIT derives the cutoff from the comparison,
rounds for either sign, clips both endpoints, and subtracts from the
total for upper ranges. The regular SSE2 and general native paths
remain available for ineligible data.

### Prepared Stock Level counts

Run all writes and check the final tables before the measurement.
Select the first N actual quantity counts, skipping the interleaved
district probes. Prepare each batch on a single worker, time execution
through reply generation including index construction, validate every
result against the frozen reads, and verify final tables again.
Use 5 warmups then rotate the batch lengths across 40 samples per
process. Each paired comparison uses the process medians, alternating
old and new releases across both seeds and CPUs 2 and 44 in six rounds.

| Counts in batch | Prior µs | Current µs | Paired time change | Faster runs |
|---:|---:|---:|---:|---:|
| 1 | 21.839 | 20.773 | −4.76% | 24/24 |
| 2 | 21.967 | 20.770 | −5.29% | 24/24 |
| 8 | 23.470 | 21.561 | −8.26% | 24/24 |
| 32 | 29.226 | 24.096 | −17.48% | 24/24 |
| 100 | 44.698 | 30.739 | −31.27% | 24/24 |

The first candidate reduced time by 27.76% for 100 counts but cost
3.91% for one. Its general SELECT routine reserved 1,272 stack bytes
and copied 1,028 bytes into the index. In the revised executable the
main routine reserves 408 bytes and the separate packed routine 136.
Neither routine calls memcpy. The integer bucket proof tests integer
cells directly, avoiding conversion to and from double.

### Complete warehouse comparison

The baseline executable is unchanged from 27841ef. Both C controls
come from 74ace02. Same frozen data, exact read and table checks,
timing boundaries and Clang settings as the preceding comparison.
SQL also checks exact reply bytes. All 720 runs matched. Times in ms
are medians for preparing and executing the current SQL. CPU denotes
the start of the mask. Changes are medians of the 15 paired execution
rate ratios. Rates count complete fixture requests per second.

| Seed | Workers | CPU | Prior SQL | Current SQL | Change | Wins | SQL prep | SQL exec | Scan C | Indexed C | C/SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 277,000 | 277,646 | +0.29% | 9/15 | 22.845 | 2.161 | 228,021 | 1,357,257 | 4.89× |
| A | 1 | 44 | 278,866 | 281,251 | +0.42% | 10/15 | 22.633 | 2.133 | 226,945 | 1,372,721 | 4.88× |
| A | 2 | 2 | 376,161 | 376,251 | -0.85% | 5/15 | 16.656 | 1.595 | 336,041 | 1,096,111 | 2.91× |
| A | 2 | 44 | 379,518 | 376,324 | -0.62% | 4/15 | 16.423 | 1.594 | 317,204 | 1,073,149 | 2.85× |
| A | 4 | 2 | 587,291 | 585,042 | +1.09% | 8/15 | 12.231 | 1.026 | 274,416 | 731,285 | 1.25× |
| A | 4 | 44 | 684,946 | 681,579 | +1.36% | 8/15 | 11.542 | 0.880 | 321,618 | 1,010,016 | 1.48× |
| B | 1 | 2 | 278,071 | 278,820 | +0.53% | 10/15 | 22.766 | 2.152 | 226,334 | 1,380,027 | 4.95× |
| B | 1 | 44 | 278,920 | 280,723 | +0.71% | 13/15 | 22.656 | 2.137 | 230,557 | 1,371,463 | 4.89× |
| B | 2 | 2 | 372,722 | 373,935 | +0.03% | 8/15 | 16.635 | 1.605 | 349,487 | 1,126,016 | 3.01× |
| B | 2 | 44 | 377,734 | 375,451 | -0.76% | 4/15 | 16.413 | 1.598 | 311,105 | 1,104,846 | 2.94× |
| B | 4 | 2 | 586,308 | 589,111 | +0.35% | 8/15 | 12.200 | 1.018 | 278,345 | 719,770 | 1.22× |
| B | 4 | 44 | 681,493 | 669,688 | -1.54% | 5/15 | 11.530 | 0.896 | 336,300 | 983,041 | 1.47× |

The paired median changed by +0.06% overall, with 92/180 wins.
For a second control, rotate two byte-identical copies of the prior
SQL release and one revised copy in all six orders twice per cell.
Across 432 more executions, the median gain against the mean of
the controls was +1.42%, +0.52% and −0.10% at 1, 2 and 4 workers.
The two identical copies differed by a median absolute 2.55%, 1.51%
and 3.75% respectively. There is no demonstrated overall speedup.

To isolate the table groups, rotate the order of all eight groups,
retaining the actual statements within each group and restoring the
original reply order for verification. Alternate prior and current
releases at one worker, two seeds and CPUs 2 and 44. Each row uses
64 pairs. The changes below use paired time ratios.

| Table | Prior µs | Current µs | Time change | Faster |
|---|---:|---:|---:|---:|
| STOCK | 532.79 | 510.75 | -4.14% | 64/64 |
| ITEM | 332.48 | 321.01 | -3.16% | 56/64 |
| ORDERS | 356.16 | 372.95 | +4.63% | 1/64 |
| DISTRICT | 88.94 | 88.83 | -0.35% | 35/64 |
| ORDER_LINE | 403.31 | 401.70 | -0.08% | 32/64 |
| CUSTOMER | 205.26 | 203.23 | -0.59% | 38/64 |
| HISTORY | 23.06 | 23.85 | +2.94% | 13/64 |
| WAREHOUSE | 79.06 | 74.10 | -5.88% | 55/64 |

Only STOCK has these count queries. It also includes 1,000 lookup
and 1,000 update statements in each trace. ORDERS and HISTORY
slowed in this comparison. Track them under I37 and I36. A group
may use the shared integer bucket proof without using the new count
kernel. Link placement and scheduling also affect these measurements.

### Range-count correctness and recovery

Checked 1,200 independent Decimal-based counts on each of the debug
and release binaries. Inputs included groups of 511, 512 and 513 rows,
deltas just outside the bins, negative and fractional values, NULLs,
a second measure, both predicate orders and keys around 2^53. Each run
used 572 prefix lookups and 220 packed scans. Other cases used the
general native query path. The integration test additionally exercises
append, replacement, group change, savepoint rollback and NULL fallback.

On a 1,024-row table in a single Docker member pinned to node 0, a
committed edit left 767 matching rows. A second writer edit yielded 766
inside the open transaction. Another session still read 767. Killed
the member with SIGKILL while the writer stayed connected and verified
exit code 137. The restarted member returned 767 at generation 4 and
rebuilt the prefix index. All five count probes used generated lookups.

The allocation probe recorded 6,972 fewer bytes per execution for
both seeds, with one and four workers. The number of allocations did
not change. One worker still made 24 munmap calls per trace. Four
workers made 89 system calls per trace including thread startup
and teardown. The isolated 1,024-row count, projection, full and
point update controls showed no system calls in their row loops.
The local analytical smoke run completed without engine errors.

The same-path control rotated two identical old executables and the
new executable in all six orders over both seeds, masks and table
offsets. The 288 verified replays confirmed STOCK at −4.51% time
(96/96 wins) and ORDERS at +4.68% (1/96 wins). The median absolute
difference between controls was 1.20% and 1.62%, respectively.
HISTORY took 2.04% longer with a control difference of 2.79%.

## Pending-order NULL guards, 2026-12-28

[Delivery SQL 14](tests/benchmark/tpcc/warehouse-sql.md#sql-14)
looks for the first order without a carrier. The C reference keeps
a pending queue per district. SQL permits arbitrary updates and
rollback, so it continues checking the current carrier. In a pure
conjunction the machine code now rejects rows with a carrier before
performing the district and warehouse comparisons. The original
bound slots, argument offsets, table order and sort proofs remain
unchanged. There is no runtime predicate sorting.

### Isolating the work

On the unchanged 55973cf binary, changing only the diagnostic SQL
to put the NULL test first reduced ORDERS time from 350.17 to
324.84 µs (paired −7.35%, 63/64 wins). A second diagnostic split
the 500 statements into three separately prepared batches. The 200
inserts took 41.48 µs, 100 latest-order lookups 94.60 µs, and 100
interleaved Delivery searches and updates 218.91 µs. Applying just
the same updates to a separate post-insert image took 78.35 µs.
The update replies and final tables matched. These measurements
include independent index construction in each batch. Their
difference is not a timer for just the SELECT instructions.

All further tests used the original SQL. Independent reconstruction
of each district from the initial image and new orders checked all
200 winning IDs and carrier updates. A separate instrumented build
counted the native filter calls for both emission orders. The
1-worker and 4-worker counts agreed. The counters are absent from
the measured binary.

| Trace | Completed candidates | NULL calls | Key comparisons before | After | Matches |
|---|---:|---:|---:|---:|---:|
| A | 2,755 | 2,855 | 5,710 | 200 | 100 |
| B | 2,865 | 2,965 | 5,930 | 200 | 100 |

### Full prepared comparison

Compare 55973cf and the current SQL executable against the two
Clang modes from 74ace02. These are local, memory-resident,
600-request traces with 4,851 or 4,852 statements. C knows the
fixture layout and emits typed results. SQL includes the general
write checks, undo and formatted replies. Timed execution includes
worker startup and join, excluding preparation, durable publication
and client I/O. All 720 executions matched the canonical reads and
all nine final tables. SQL also matched every reply byte.

Median requests/s for 15 rotations per cell. CPU starts a contiguous
worker mask. Changes compare paired execution rates. Milliseconds
show current SQL preparation and execution separately.

| Seed | Workers | CPU | Prior SQL | Current SQL | Change | Wins | SQL prep | SQL exec | Scan C | Indexed C | C/SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 278,209 | 281,869 | +1.02% | 13/15 | 22.924 | 2.129 | 226,031 | 1,356,515 | 4.81× |
| A | 1 | 44 | 279,919 | 283,348 | +1.18% | 15/15 | 22.723 | 2.118 | 220,907 | 1,362,812 | 4.81× |
| A | 2 | 2 | 374,519 | 376,284 | -0.36% | 5/15 | 16.780 | 1.595 | 317,422 | 1,088,062 | 2.89× |
| A | 2 | 44 | 377,087 | 383,010 | +1.58% | 12/15 | 16.412 | 1.567 | 315,301 | 1,087,786 | 2.84× |
| A | 4 | 2 | 584,407 | 587,077 | +0.68% | 8/15 | 12.153 | 1.022 | 270,656 | 788,383 | 1.34× |
| A | 4 | 44 | 678,820 | 683,850 | +1.51% | 9/15 | 11.564 | 0.877 | 308,939 | 1,024,494 | 1.50× |
| B | 1 | 2 | 277,463 | 282,350 | +1.55% | 11/15 | 22.942 | 2.125 | 228,463 | 1,363,900 | 4.83× |
| B | 1 | 44 | 278,577 | 283,088 | +1.72% | 14/15 | 22.817 | 2.119 | 229,865 | 1,362,905 | 4.81× |
| B | 2 | 2 | 374,345 | 376,695 | +1.02% | 11/15 | 16.647 | 1.593 | 321,380 | 1,101,024 | 2.92× |
| B | 2 | 44 | 372,893 | 377,201 | +1.31% | 14/15 | 16.550 | 1.591 | 315,740 | 1,113,513 | 2.95× |
| B | 4 | 2 | 594,342 | 599,225 | -0.64% | 7/15 | 12.018 | 1.001 | 264,636 | 752,331 | 1.26× |
| B | 4 | 44 | 677,698 | 680,950 | +0.56% | 9/15 | 11.578 | 0.881 | 327,432 | 970,533 | 1.43× |

The median paired change was +1.17% with 128/180 wins. A further
432 executions rotated two identical copies of 55973cf and the new
binary in all six orders twice per cell. Against the arithmetic
mean of those controls, SQL gained 1.61%, 1.79% and 2.92% at one,
two and four workers (42, 43 and 33 wins in 48 triples each).
Median absolute control differences were 0.92%, 0.93% and 2.86%.
The four-worker result is close to the control variation.

### Per-table controls

The two-version table comparison showed ORDERS down from 350.62 to
326.59 µs (paired −6.98%, 64/64 wins). In a further 288 runs, each
process used the same executable pathname. Rotate three versions
in all six orders, both seeds, CPUs 2 and 44 and the eight possible
starting tables. Time each single-worker group only after preparation
and validate the recombined replies and all tables. Times below
are medians in µs. Percentages are paired time changes.

| Table | 27841ef | 55973cf | Current | vs 27841ef | Wins | vs 55973cf | Wins |
|---|---:|---:|---:|---:|---:|---:|---:|
| STOCK | 512.45 | 487.66 | 510.54 | -0.26% | 52/96 | +4.78% | 2/96 |
| ITEM | 331.48 | 319.52 | 319.83 | -3.76% | 86/96 | +0.10% | 47/96 |
| ORDERS | 348.39 | 341.74 | 317.09 | -8.62% | 96/96 | -7.26% | 96/96 |
| DISTRICT | 89.35 | 87.58 | 92.74 | +4.46% | 15/96 | +5.81% | 7/96 |
| ORDER_LINE | 400.51 | 400.87 | 403.62 | +0.55% | 42/96 | +0.43% | 39/96 |
| CUSTOMER | 202.15 | 202.33 | 206.12 | +1.94% | 17/96 | +2.28% | 21/96 |
| HISTORY | 23.18 | 23.70 | 22.29 | -3.67% | 80/96 | -5.42% | 89/96 |
| WAREHOUSE | 73.56 | 74.08 | 79.07 | +7.24% | 6/96 | +7.00% | 9/96 |

The ORDERS loss tracked under I37 is recovered against both releases.
The two earlier executables also shifted relative to each other in
this run, so their original difference has no established cause.
The timed STOCK, DISTRICT, CUSTOMER and WAREHOUSE groups do not
execute this new NULL test. Their slowdowns relative to 55973cf
need investigation (I38). The unchanged-executable predicate-order
control moved every group except ORDERS by less than 0.4%.

### Additional correctness checks

The actual job fixture selected IDs 3, 4 and 2 after the initial
read, delivery and reopening an earlier job. Rolling back to the
savepoint restored ID 3. Debug and release each matched an
independent 864-case test of NULL placement, equality, inequality,
IN, BETWEEN, column comparisons and stable row limits, plus 800
ordered result sets. The previous release and both current builds
returned identical bytes for inner joins, left joins with unmatched
rows, deferred right-hand NULL tests and grouped counts.

In a Docker member bound to node 0 on CPUs 1 and 65, committing
the delivery of job 31 left job 32 next in a 384-row table. A new
transaction reopened job 1. Its own first-row query returned 1,
while a separate reader still saw 32. Killed the member with the
writer connected, checked exit 137, restarted it and verified job
32 at the original committed generation. The ordered native path
was active on all five queries.

Allocation counts, reallocations, frees and allocation bytes
matched 55973cf on both seeds with one and four workers. The
single-worker interval made 24 munmap calls per trace. Four workers
made 90 and 89 system calls including startup and teardown.
The 1,024-row count, projection and update probes each reported
zero system calls in the isolated operation. The five-query local
analytical smoke run completed without engine errors.

## Prepared UPDATE copies, 2026-12-28

[New Order and Payment statements 5–9](tests/benchmark/tpcc/warehouse-sql.md#sql-5)
and [Delivery statements 15–17](tests/benchmark/tpcc/warehouse-sql.md#sql-15)
execute 1,800 updates per trace. The indexed C reference writes to
known cells. The SQL worker can avoid copying its prepared plans
while still checking each proposed value and recording undo.

Disassembly of the optimized 0f2b598 executable showed one 216-byte
copy from the worker queue, then two 160-byte predicate copies
inside Update::execute. The new worker borrows the first binding,
passes a mutable reference to the native mutation frame and
discards the binding in place after execution. All three calls
disappeared from the two functions. The SET expressions still
read the pre-update row. No generated SQL text changed.

### Copy counts

In a separate diagnostic executable, wrap memcpy, memmove and
memset at link time. Enable counters only around execution of an
already prepared batch. These counts exclude inlined loads and
stores. They measure calls to the wrapped routines, not DRAM traffic.

| Seed | Workers | Prior memcpy calls | Current calls | Prior bytes | Current bytes |
|---|---:|---:|---:|---:|---:|
| A | 1 | 22,605 | 17,205 | 1,145,138 | 180,338 |
| B | 1 | 22,627 | 17,227 | 1,145,194 | 180,394 |
| A | 4 | 22,614 | 17,214 | 1,147,970 | 183,170 |
| B | 4 | 22,636 | 17,236 | 1,148,026 | 183,226 |

Each run removed 5,400 calls and 964,800 bytes (84.0–84.3%).
The memmove, memset and zeroed allocation totals stayed the same.

### Whole trace throughput

Rotate 0f2b598, current prepared SQL, scan C and indexed C using
the same saved inputs. Both C modes use the optimized Clang build
from 74ace02 with native tuning, full LTO, PGO and pthreads.
Each local TPC-C-style trace has 600 requests in five phases.
Time execution, including worker startup and join, with preparation
outside the interval. C produces typed results. SQL includes
constraint checks, undo and reply formatting. The test excludes
durable publication and client I/O. All 720 executions matched
the expected reads and nine final tables. SQL also checked the
complete replies. These rates measure requests per second.

Each row shows 15 rotations. CPU is the start of the affinity mask.
The percentage is the median paired change, which can differ from
the ratio of the two medians. Preparation and execution are in ms.

| Seed | Workers | CPU | Prior SQL | Current SQL | Change | Wins | SQL prep | SQL exec | Scan C | Indexed C | C/SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 279,285 | 284,409 | +1.75% | 14/15 | 22.730 | 2.110 | 229,009 | 1,359,139 | 4.78× |
| A | 1 | 44 | 282,698 | 284,906 | +0.53% | 13/15 | 22.632 | 2.106 | 225,479 | 1,372,498 | 4.82× |
| A | 2 | 2 | 381,684 | 383,088 | +0.66% | 9/15 | 16.630 | 1.566 | 315,502 | 1,094,703 | 2.86× |
| A | 2 | 44 | 380,704 | 382,386 | +0.23% | 8/15 | 16.447 | 1.569 | 305,842 | 1,088,694 | 2.85× |
| A | 4 | 2 | 562,340 | 576,613 | +1.09% | 8/15 | 12.257 | 1.041 | 268,017 | 766,235 | 1.33× |
| A | 4 | 44 | 680,409 | 693,948 | +0.28% | 9/15 | 11.557 | 0.865 | 339,933 | 1,018,809 | 1.47× |
| B | 1 | 2 | 282,478 | 284,639 | +0.58% | 10/15 | 22.649 | 2.108 | 225,568 | 1,375,115 | 4.83× |
| B | 1 | 44 | 285,031 | 286,521 | +0.30% | 10/15 | 22.492 | 2.094 | 225,892 | 1,374,548 | 4.80× |
| B | 2 | 2 | 376,293 | 376,236 | -0.02% | 7/15 | 16.628 | 1.595 | 330,427 | 1,078,828 | 2.87× |
| B | 2 | 44 | 381,448 | 382,208 | +0.39% | 8/15 | 16.370 | 1.570 | 310,711 | 1,134,954 | 2.97× |
| B | 4 | 2 | 641,825 | 583,484 | -9.90% | 6/15 | 12.252 | 1.028 | 262,249 | 757,445 | 1.30× |
| B | 4 | 44 | 682,901 | 656,294 | -3.48% | 4/15 | 11.433 | 0.914 | 347,879 | 985,218 | 1.50× |

Median paired throughput changed by +0.40% (106 wins in 180
comparisons). In another 432 executions, rotate all six orders
of two copies of 0f2b598 and the new build. Against the mean of
those two controls, the median change was +0.87%, +0.27% and
+0.06% at one, two and four workers, winning 36, 32 and 24 of
48 triples. The median absolute differences *between controls*
were 0.77%, 1.30% and 3.90%.

Trace B slowed on both four-worker masks in the first comparison.
Repeated it with a single executable path, rotating the same three
binaries through all six orders eight times per mask (288 runs).
The earlier large declines did not repeat. The results do not
establish a four-worker throughput improvement.

| CPUs | Control 1 req/s | Control 2 req/s | New req/s | Median absolute control difference | New vs mean | Wins |
|---|---:|---:|---:|---:|---:|---:|
| 2–5 | 582,048 | 581,582 | 582,190 | 3.15% | +0.37% | 26/48 |
| 44–47 | 675,142 | 674,784 | 670,325 | 2.80% | −0.85% | 21/48 |

### Isolated groups

Each single-worker process verified every reply and the final state
after executing eight groups. Rotate the first group, seed, CPU and
release with the same executable path. Times are median µs across
96 triples. Changes and wins compare elapsed time with 0f2b598.

| Group | 55973cf | 0f2b598 | Current | Time change | Wins |
|---|---:|---:|---:|---:|---:|
| STOCK | 487.64 | 509.12 | 491.98 | -3.47% | 94/96 |
| ITEM | 321.62 | 321.05 | 327.77 | +2.52% | 18/96 |
| ORDERS | 340.95 | 318.72 | 318.29 | -0.04% | 50/96 |
| DISTRICT | 88.53 | 93.00 | 89.11 | -4.94% | 86/96 |
| ORDER_LINE | 400.19 | 400.84 | 401.89 | +0.71% | 35/96 |
| CUSTOMER | 200.77 | 204.84 | 202.37 | -0.92% | 60/96 |
| HISTORY | 23.62 | 22.24 | 21.95 | -2.03% | 68/96 |
| WAREHOUSE | 73.73 | 79.01 | 73.94 | -6.50% | 89/96 |

The isolated copy counters fell by exactly 536 bytes per UPDATE
in all six affected groups. That is 536,000 bytes for STOCK,
160,800 for DISTRICT, 107,200 for CUSTOMER and 53,600 each for
ORDERS, ORDER_LINE and WAREHOUSE. No change for ITEM or HISTORY.
Each group had identical allocation, reallocation and free counts
and allocation bytes across versions on both seeds. The read-only
ITEM slowdown also appeared in the two-version control (+2.91%).
Six functions on its execution path had identical instruction
sequences after masking branch destinations and RIP-relative
displacements. Some addresses changed. This does not establish
the reason for the timing difference.

### Warehouse allocation diagnostic

The 100 Payment updates on WAREHOUSE still made 912 allocations
in isolation on each seed. The one-row table falls below the
64-row threshold for a single-column index. Without evidence of a
distinct key, the current path stages an entire candidate row.

To isolate this cost on trace A, replace the six unrelated text
fields with NULL in a scratch fixture and restore them one at a
time. With the primary key, allocations rose from 312 to 912 in
steps of 100. Restoring the 50 bytes of strings per row increased
total allocation by exactly 5,000 bytes. In a separate control
using only NOT NULL on the same key column, the count stayed at
12 for all seven variants. Both controls checked all replies and
final values against the corresponding inputs. No diagnostic
fixture was used in the timing comparison. A singleton has no
other row with which to collide. Any future shortcut must retain
required-column checks, references, CHECK rules and undo.

### Correctness and recovery

The native worker regression test checked two statements and the
address of the predicate used by the second. It failed on the old
worker after the correct replies and passed on the revised worker.
The live fixture read the original quantity into a second column,
rejected an invalid key, restored a savepoint and rolled back a
filtered DELETE. Debug and release each passed 276 tests, 864
ordered NULL cases and 800 ordered result sets.

On the single physical node, the Docker writer saw job 1 privately
while a second client still saw job 32. SIGKILL and cold restart
returned job 32 at generation 4. Both inputs recovered all nine
tables and every reply via the socket and mapped transports. Two
virtual nodes, each with its own Docker member, passed active kill,
promotion, rejoin, failback and cold restart. The host does not
provide a second physical node.

Guest resets verified balances and ledger state through open, staged
and acknowledged writes, including reused slots. The five-query
analytical smoke run completed without engine errors. Full-trace
allocation counts and bytes matched 0f2b598. The single-worker
interval made 24 munmap calls per trace. Four workers made 89
system calls per trace, including startup and teardown. The
isolated 1,024-row UPDATE probes made none.

## One-row warehouse payments, 2026-12-28

[Payment SQL 8](tests/benchmark/tpcc/warehouse-sql.md#sql-8)
adds an amount to W_YTD. The indexed C program sums payments
per worker and changes just the total. SQL must expose each new
value to the next statement. It now journals only the assigned
cells when the live table has a single row and no CHECK or
foreign-key evaluation needs a full candidate. A key cannot
collide with a different row until a second row exists. Determine
this at execution, including after an INSERT in the same batch.

### Prepared execution

Use the same two 600-request local TPC-C-style traces, unchanged
schema and inputs, 674e9a9 as prior SQL and 74ace02 Clang with
native optimization, full LTO, PGO and pthreads. Each row gives
medians across 15 rotations with a contiguous affinity mask
starting at CPU. Rates are requests/s, percentages are paired
changes and times are ms. Exclude preparation, client I/O and
durable publication. Include worker startup, join and SQL reply
formatting. C emits typed results. All 720 executions verified
the reads and nine final tables. SQL also verified each reply.

| Seed | Workers | CPU | Prior SQL | Current SQL | Change | Wins | SQL prep | SQL exec | Scan C | Indexed C | C/SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 283,548 | 290,236 | +2.31% | 14/15 | 22.691 | 2.067 | 220,897 | 1,368,123 | 4.71× |
| A | 1 | 44 | 285,691 | 292,031 | +2.50% | 14/15 | 22.537 | 2.055 | 225,567 | 1,366,254 | 4.68× |
| A | 2 | 2 | 381,515 | 395,656 | +4.21% | 15/15 | 16.622 | 1.516 | 332,367 | 1,080,124 | 2.73× |
| A | 2 | 44 | 384,892 | 391,730 | +2.56% | 11/15 | 16.299 | 1.532 | 322,707 | 1,103,895 | 2.82× |
| A | 4 | 2 | 591,238 | 606,939 | +2.61% | 13/15 | 12.029 | 0.989 | 273,126 | 750,279 | 1.24× |
| A | 4 | 44 | 674,212 | 702,998 | +3.70% | 12/15 | 11.461 | 0.853 | 341,815 | 1,012,634 | 1.44× |
| B | 1 | 2 | 282,905 | 290,687 | +2.70% | 15/15 | 22.766 | 2.064 | 227,494 | 1,358,164 | 4.67× |
| B | 1 | 44 | 286,292 | 292,413 | +2.11% | 14/15 | 22.693 | 2.052 | 226,280 | 1,371,194 | 4.69× |
| B | 2 | 2 | 377,690 | 391,247 | +3.03% | 15/15 | 16.599 | 1.534 | 329,990 | 1,105,363 | 2.83× |
| B | 2 | 44 | 378,353 | 388,576 | +2.41% | 15/15 | 16.428 | 1.544 | 343,921 | 1,119,708 | 2.88× |
| B | 4 | 2 | 590,283 | 615,618 | +4.30% | 8/15 | 12.135 | 0.975 | 276,066 | 742,814 | 1.21× |
| B | 4 | 44 | 683,313 | 709,117 | +3.12% | 12/15 | 11.595 | 0.846 | 343,162 | 986,771 | 1.39× |

Median paired improvement was 2.68%, with 158 wins in 180
comparisons. Another 432 runs rotated two identical copies of
674e9a9 and the new executable. The following changes compare the
new rate with the mean of the controls. The four-worker effect was
smaller than typical variation between controls on CPUs 2–5.
On CPUs 44–47 the four-worker change was +5.40% with 21/24 wins
and a median absolute control gap of 2.17%.

| Workers | Median absolute control gap | Change | Wins |
|---:|---:|---:|---:|
| 1 | 0.71% | +2.40% | 46/48 |
| 2 | 1.09% | +3.42% | 47/48 |
| 4 | 4.44% | +2.96% | 34/48 |

### Attribution

A separate instrumented replay measured calls between completed
preparation and the return of each group. WAREHOUSE allocations
fell from 912 to 12, allocated bytes from 58,592 to 10,792 and
frees from 938 to 38 on each seed. The 900 avoided allocations
include 600 unchanged text fields. All seven other groups matched
their original allocation and memory-operation counts. Both
whole traces used 600 fewer out-of-line memcpy calls (5,000 bytes)
and 100 fewer memset calls (2,000 bytes). The four-worker
memmove byte count rose from 432 to 480 in the diagnostic run.
All fourteen combinations of zero through six text fields and
PRIMARY KEY versus NOT NULL now allocate 12 times.

Median group time in µs for 96 triples at a single executable path
with rotated CPU, input, version and group order. Paired changes
and wins are against 674e9a9. The separate two-version comparison
also improved WAREHOUSE in 64/64 pairs (−59.32%).

| Group | 0f2b598 | 674e9a9 | Current | Time change | Wins |
|---|---:|---:|---:|---:|---:|
| STOCK | 511.31 | 490.64 | 490.48 | -0.41% | 56/96 |
| ITEM | 321.30 | 325.29 | 321.78 | -1.16% | 68/96 |
| ORDERS | 318.42 | 318.57 | 318.33 | +0.37% | 43/96 |
| DISTRICT | 93.06 | 88.88 | 88.95 | +0.74% | 41/96 |
| ORDER_LINE | 401.31 | 402.49 | 397.94 | -1.01% | 66/96 |
| CUSTOMER | 205.88 | 200.91 | 202.35 | +0.53% | 40/96 |
| HISTORY | 22.39 | 21.97 | 21.46 | -2.47% | 74/96 |
| WAREHOUSE | 78.98 | 74.68 | 29.68 | -59.70% | 96/96 |

### Correctness checks

The original worker replaced the row and text buffers even while
returning the right result. The new test verifies storage identity,
then adds a second row and attempts a conflicting key edit in the
same prepared program. Both the one-worker and two-worker failures
restored all values on both tables. A second test verifies composite
key edits, NULL rejection, outgoing references, CHECK and rollback.
Both debug and release passed all 278 tests.

A disposable Docker member on node 0 committed warehouse ID 9,
Seoul, total 125. The active writer changed the key to 2 and the
total to 130 while a separate client still saw the committed row.
After SIGKILL the member restarted at generation 4 with ID 9,
Seoul and total 125. Both traces passed the socket and mapped
transport recovery checks for every reply and all nine tables.

Whole-trace allocation counts fell from 1,744 to 844 at one worker
and from 1,773 to 873 at four workers. Both seeds allocated 47,800
fewer bytes in each case. Single-worker execution made 24 system
calls and four workers made 91 and 89. All isolated 1,024-row
UPDATE probes reported zero system calls. The five local analytical
queries completed without engine errors. Two virtual NUMA nodes
passed kill, promotion, failback and cold restart. The guest reset
tests passed. The host has one physical node. I41 and I42 are
independent standalone consistency issues found during this work.

## Standalone reference checks, 2026-12-28

This correctness change checks parent edits before a standalone
statement or explicit transaction publishes a candidate. The
strict prepared workers in these traces do not accept foreign-key
catalogs and did not invoke the standalone check.

Rotate the previous 4f85067 release, current SQL, and the same
scan and indexed Clang C binaries from 74ace02 on the two frozen
600-request workloads. CPU is the first CPU of the worker mask.
Use 15 rotations per row, requests/s and separate SQL times in ms.
Preparation is outside execution. Worker setup and join are inside.
SQL includes reply formatting. C returns typed results. The timed
interval excludes durable publication and client I/O. All 720
replays matched the reads and final tables. Every SQL reply matched.

| Seed | Workers | CPU | Prior SQL | Current SQL | Change | Wins | SQL prep | SQL exec | Scan C | Indexed C | C/SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 290,577 | 286,277 | -1.05% | 1/15 | 22.798 | 2.096 | 225,390 | 1,351,026 | 4.72× |
| A | 1 | 44 | 293,521 | 290,441 | -1.19% | 0/15 | 22.580 | 2.066 | 227,603 | 1,383,295 | 4.76× |
| A | 2 | 2 | 394,796 | 391,589 | -1.33% | 3/15 | 16.708 | 1.532 | 300,639 | 1,088,348 | 2.78× |
| A | 2 | 44 | 395,604 | 393,189 | -0.97% | 4/15 | 16.344 | 1.526 | 304,725 | 1,072,791 | 2.73× |
| A | 4 | 2 | 607,375 | 596,671 | -0.25% | 7/15 | 12.178 | 1.006 | 275,384 | 785,346 | 1.32× |
| A | 4 | 44 | 700,024 | 704,537 | +1.35% | 8/15 | 11.639 | 0.852 | 307,744 | 988,385 | 1.40× |
| B | 1 | 2 | 284,405 | 275,902 | -2.63% | 1/15 | 23.197 | 2.175 | 223,524 | 1,346,378 | 4.88× |
| B | 1 | 44 | 293,736 | 285,689 | -2.50% | 0/15 | 22.795 | 2.100 | 229,371 | 1,366,659 | 4.78× |
| B | 2 | 2 | 384,287 | 378,817 | -0.54% | 7/15 | 16.731 | 1.584 | 310,254 | 1,114,643 | 2.94× |
| B | 2 | 44 | 392,503 | 383,706 | -2.01% | 2/15 | 16.369 | 1.564 | 302,168 | 1,094,797 | 2.85× |
| B | 4 | 2 | 613,863 | 595,975 | -2.91% | 6/15 | 12.314 | 1.007 | 290,366 | 746,026 | 1.25× |
| B | 4 | 44 | 701,475 | 705,466 | +1.35% | 8/15 | 11.656 | 0.851 | 353,838 | 959,960 | 1.36× |

The median paired rate fell 1.37% with 47/180 wins. A repeat using
two identical controls and all six orders measured 432 executions.

| Workers | Median absolute control gap | Change vs mean of controls | Wins |
|---|---:|---:|---:|
| 1 | 0.76% | −1.62% | 4/48 |
| 2 | 1.09% | −1.15% | 11/48 |
| 4 | 2.72% | −0.71% | 21/48 |

The one-worker decline exceeded typical control variation.
Four-worker results were inside that variation. Six normalized
SELECT instruction streams remained identical while some code
addresses changed. This is insufficient to attribute the slowdown
to code placement. Track the regression independently of the
standalone integrity fix.

The previously measured binary allowed orphaning updates and
deletes. Both builds now reject all eight direct, joined, MERGE and
DDL variants. The file-backed test checked the live database after
each rejection. A failed local commit preserved the original file.
After child repair, both keys changed together. A compiled PL/SQL
DELETE and synonym UPDATE also returned ORA-02291.

The HA test rejected an invalid commit without publishing a new
generation. After updating both parent and child to 9, a separate
transaction changed the warehouse ID from 9 to 2 and total from
125 to 130. SIGKILL on physical node 0 and restart reopened
generation 9, restoring warehouse ID 9 and total 125, and retained
the repaired keys in both tables. Deleting the parent still failed.
This HA restart check uses the typed catalog. Standalone JSON
metadata restoration remains separate.

The final build retained 844 allocations with one worker and 873
with four workers on each trace. Reallocations and frees matched
4f85067. Allocation bytes rose by eight at one worker and 32 at
four. The new transaction marker resides in Store, which each
partition owns. The measurements do not establish why timing
changed. The one-worker run made 24 system calls and four workers
made 89 on both inputs. The isolated UPDATE probes made none.
Virtual HA failover, guest power resets and the five-query local
analytical smoke test passed.

## Standalone restart and key binding, 2026-12-28

M39ac3b compares e69371a with versioned local persistence and shared
reference binding. The strict warehouse plan has no foreign keys.
A change in this table cannot be attributed to faster constraint checks.
The [19 SQL shapes](tests/benchmark/tpcc/warehouse-sql.md), seeds,
reference executable and expected outputs are unchanged. The clocks
exclude fixture loading, SQL preparation and C scheduling. Execution
includes the SQL reply writer. The C reference returns typed results.
Neither timer includes replication. Rates are local mixed requests/s.

Each group uses 15 rounds alternating order. CPU denotes the first of
the contiguous pinned workers. All 720 runs matched their expected
outputs. Paired changes are medians of ratios, so they may differ from
the ratio of two group medians.

| Seed | Workers | CPU | Prior SQL | SQL | Paired | Wins | Prepare ms | Execute ms | Scan C | Indexed C | C / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 2 | 287,328 | 290,833 | +1.66% | 12/15 | 23.119 | 2.063 | 215,543 | 1,349,546 | 4.64× |
| A | 1 | 44 | 292,782 | 294,985 | +0.40% | 10/15 | 22.849 | 2.034 | 227,494 | 1,362,782 | 4.62× |
| A | 2 | 2 | 390,650 | 391,662 | +0.47% | 10/15 | 17.204 | 1.532 | 289,379 | 1,033,166 | 2.64× |
| A | 2 | 44 | 398,291 | 397,894 | +0.37% | 9/15 | 16.583 | 1.508 | 318,153 | 1,103,714 | 2.77× |
| A | 4 | 2 | 600,857 | 603,157 | +0.11% | 8/15 | 12.281 | 0.995 | 272,104 | 768,675 | 1.27× |
| A | 4 | 44 | 680,624 | 707,095 | +1.88% | 11/15 | 11.532 | 0.849 | 336,267 | 992,713 | 1.40× |
| B | 1 | 2 | 287,125 | 289,375 | +1.28% | 12/15 | 22.760 | 2.073 | 218,956 | 1,363,277 | 4.71× |
| B | 1 | 44 | 289,979 | 293,809 | +0.69% | 13/15 | 22.514 | 2.042 | 222,593 | 1,368,825 | 4.66× |
| B | 2 | 2 | 389,190 | 392,175 | +0.21% | 8/15 | 16.451 | 1.530 | 298,596 | 1,077,402 | 2.75× |
| B | 2 | 44 | 391,890 | 397,276 | +1.28% | 8/15 | 16.149 | 1.510 | 344,960 | 1,133,502 | 2.85× |
| B | 4 | 2 | 604,252 | 617,950 | +0.01% | 8/15 | 11.858 | 0.971 | 271,735 | 759,703 | 1.23× |
| B | 4 | 44 | 702,047 | 711,302 | +0.46% | 8/15 | 11.384 | 0.844 | 331,584 | 952,847 | 1.34× |

Median change over 180 pairs was +0.65%, with 117 wins. A further
432 executions compared the new binary with two identical prior copies
in rotating order. The control spread is the median absolute difference
between those copies. The four-worker shift is inside that spread.

| Workers | CPU | Groups | Control | Spread | SQL vs midpoint | Wins |
|---:|---|---:|---:|---:|---:|---:|
| 1 | 2 | 24 | +0.04% | 1.03% | +0.75% | 19 |
| 1 | 44 | 24 | +0.07% | 0.48% | +0.98% | 20 |
| 1 | Both | 48 | +0.07% | 0.75% | +0.81% | 39 |
| 2 | 2 | 24 | -0.12% | 1.03% | +0.47% | 16 |
| 2 | 44 | 24 | +0.07% | 0.69% | +0.32% | 16 |
| 2 | Both | 48 | +0.00% | 0.94% | +0.35% | 32 |
| 4 | 2 | 24 | -1.28% | 5.93% | +3.47% | 15 |
| 4 | 44 | 24 | -0.25% | 2.78% | +0.69% | 15 |
| 4 | Both | 48 | -0.37% | 3.80% | +1.46% | 30 |

One-worker controls rose 0.81% compared with e69371a. That does not
settle I43 against 4f85067. Repeat the three builds on identical masks
before attributing a change to layout or generated instructions.

### Allocations for a composite reference at commit

The direct in-memory probe uses the existing global allocation meter
from tests/benchmark/tpcc/costs/meter.rs, CPU 44 and the previous and
current release libraries. Create P(A,B,PRIMARY KEY(A,B)) containing
(2,3). Populate C(X,Y) with N copies of that pair outside the meter.
Declare FOREIGN KEY(X,Y) REFERENCES P(A,B) or omit the target list to
use the composite primary key. Begin a snapshot. Measure Store::commit
only. Finally replace Y in the last child with 8 and require ORA-02291.
This isolates final validation from INSERT and SQL preparation.

| Children | Prior explicit allocations | Prior implicit allocations | New allocations, either form | New bytes |
|---:|---:|---:|---:|---:|
| 1 | 2 | 5 | 1 | 32 |
| 64 | 128 | 320 | 1 | 32 |
| 1,024 | 2,048 | 5,120 | 1 | 32 |
| 8,192 | 16,384 | 40,960 | 1 | 32 |

At 8,192 rows the previous requests totaled 524,288 and 933,888 bytes.
The resolver now builds one pair of positions per component for the
whole scan. A missing last key still fails all sizes. The parent has
one row here. Larger parents can still require a linear search for
every child, and individual write validation binds separately.

For the warehouse traces, the one-worker execution window recorded
844 allocations, 11 reallocations and 24 munmap calls for each seed.
Four workers recorded 873 allocations, 10 reallocations and 90 or 93
system calls, including worker launch and teardown. The isolated
1,024-row count, projection and UPDATE samples had zero system calls.
The five adapted analytical queries completed with a sum of medians of
8.097 ms. This is a smoke measurement on the small resident fixture.

### Restart, publication and failure checks

Debug and release passed 288 tests each. Both live shells protected
the saved bytes on seven rejected commands. The release passed the
explicit NUMA placement and publication fault tests, four durable batch
comparisons, scoped shared replies, warm promotion, failback, cold
restart and guest resets. Docker on physical node 0 recovered the
acknowledged warehouse ID 9 and total 125 at generation 9 after SIGKILL,
discarded private ID 2 and total 130 and still rejected parent deletion.
The two-node case ran in a VM with one member per virtual memory node.


### Requests with individual HA commits

The [durable driver](tests/benchmark/tpcc/commits.rs) measures each
request through the local service. Each run has 400 separately committed
writes and 200 reads. Unlike the prepared worker benchmark, the clock
includes client framing, server processing and publication. These are
single runs per client count, without a claim of statistical significance.

| Seed | Clients | Requests/s | p50 ms | p95 ms | p99 ms |
|---|---:|---:|---:|---:|---:|
| A | 1 | 41.50 | 34.258 | 41.236 | 47.264 |
| A | 2 | 42.01 | 65.515 | 82.893 | 89.659 |
| A | 4 | 40.12 | 83.822 | 164.534 | 179.351 |
| B | 1 | 39.72 | 33.447 | 43.612 | 50.400 |
| B | 2 | 40.77 | 66.362 | 81.434 | 95.159 |
| B | 4 | 40.87 | 103.137 | 164.724 | 173.643 |

All six trials reached generation 402 with zero serialization retries.
For each trial the driver killed a primary with an open warehouse edit,
then verified all nine tables after standby takeover and again after a
cold restart. A separate shared-client comparison checked the bytes
in 64 alternating pairs against a reused socket buffer.

## Prepared warehouse and analytical rerun, 2026-12-28

Release d03d020 completed 720 matched comparisons with the earlier
prepared build and both Clang modes. Four workers on CPUs 44–47
reached 718,128 and 701,160 requests/s. Indexed Clang reached
986,219 and 968,797. The per-shape run added 570 timed, verified
single-worker batches. The analytical run checked five queries on
two placements and in two modes, with 105 measurements per cell.
The strict batch API rejected all five. Analytical timing therefore
uses pre-parsed SQL with runtime binding, alongside the text control.

The [full report](docs/oracle-rust-prepared-benchmarks-2026-12-28.md)
contains the 19 isolated and mixed statement rates, transaction
breakdown, five analytical query rates and published comparisons
for TimesTen, Volt, SingleStore, Exasol and ClickHouse.

## TPC-H SF1 query validation, 2026-12-28

Release 581ca82 attempted all 22 TPC-H QGEN queries on 8,661,245 DBGEN
rows at scale factor 1. No query produced a validated answer. The
generated suite returned 11 SQL errors, 10 allocation failures under
an 18 GiB address-space cap and one timeout. Nine permitted syntax
retries and five Appendix B variants yielded no validated rates.
The [SF1 report](docs/oracle-rust-tpch-sf1-2026-12-28.md) records each
query outcome, the Q6 numeric boundary reproduction and the run scope.
