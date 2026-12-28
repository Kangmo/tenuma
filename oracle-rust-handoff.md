# CTO Handoff — oracle-rust

## Goal change, 2026-12-28

Compatibility is now sustained at the **SQL and PL/SQL language level
only**. Wire/protocol compatibility with `sqlplus` (TNS/TCX) is dropped
as a requirement: the M9 checksum/ACCEPT work stays as evidence and
local-transport support, issue I1 is withdrawn, and milestone M18
(`sqlplus` interop) is cancelled. Open work is language compatibility
(see `oracle-rust-sql-gaps.md`, `oracle-rust-plsql-gaps.md`, issues
I4/I5/I7/I8), resident/HA execution, and benchmarks. This scope
applies to both the resident engine update and the historical
snapshot below.

## Resident engine update, 2026-12-28

The current entry points and deployment commands are in [README.md](README.md). The original handoff below is a historical snapshot.

- [Restart and key binding](oracle-rust-benchmarks.md#standalone-restart-and-key-binding-2026-12-28) closes I42 for newly written catalogs. A referenced key cannot silently disappear on rename. Older JSON did not retain table constraints. Back up before upgrade and recover missing declarations from authoritative DDL. Four-worker prepared SQL on CPUs 44–47 reached 707,095 and 711,302 requests/s versus 992,713 and 952,847 indexed Clang. Work remaining includes I43, safe standalone file publication and physical multi-node testing.
- [Local reference validation](oracle-rust-benchmarks.md#standalone-reference-checks-2026-12-28) rejects orphaning writes before publication. I41 is fixed while the constraints are loaded. I42 tracked the restart defect fixed in the subsequent build. HA recovered the repaired parent and child and rejected a fresh parent delete. Prepared SQL reached 704,537 and 705,466 requests/s on CPUs 44–47 against indexed Clang at 988,385 and 959,960. I43 tracks a 1.62% single-worker decline in the controls.
- [One-row warehouse payments](oracle-rust-benchmarks.md#one-row-warehouse-payments-2026-12-28) eliminated 900 of 912 allocations and cut isolated WAREHOUSE time 59.70%. Across both local traces prepared SQL gained 2.68% in paired comparisons. Four workers on CPUs 44–47 reached 702,998 and 709,117 requests/s versus 1,012,634 and 986,771 for indexed Clang. Control variation remains large on CPUs 2–5. See I41 and I42 for independent local reference validation and persistence gaps.
- [Prepared UPDATEs](oracle-rust-benchmarks.md#prepared-update-copies-2026-12-28) now run in place. Each of the two local warehouse traces avoided 5,400 memcpy calls and 964,800 copied bytes. Median paired throughput rose 0.40%. Four workers on CPUs 44–47 reached 693,948 and 656,294 requests/s versus 1,018,809 and 985,218 for indexed Clang. A fixed-path repeat put the change for the slower trace inside control variation. I39 tracks read-only ITEM time and I40 tracks 900 extra allocations in the one-row WAREHOUSE group.

- [Pending-order NULL guards](oracle-rust-benchmarks.md#pending-order-null-guards-2026-12-28) reduced generated key comparisons from 5,710 and 5,930 to 200 per trace. ORDERS took 7.26% less time in the three-release control. On CPUs 44–47 SQL reached 683,850 and 680,950 requests/s versus 1,024,494 and 970,533 for indexed Clang. The four-worker gain is close to the control variation. I37 recovered, and I38 tracks isolated regressions in other table groups.
- [Native range counts](oracle-rust-benchmarks.md#native-sql-range-counts-2026-12-28) cut the time for 100 prepared Stock Level counts by 31.27%. The mixed workload remained flat at +0.06%. On CPUs 44–47 SQL reached 681,579 and 669,688 requests/s versus 1,010,016 and 983,041 for indexed Clang. Docker cold recovery returned the committed 767 after a private count of 766 at SIGKILL. ORDERS and HISTORY timings remain open under I37 and I36.
- [Indexed C stock counts](oracle-rust-benchmarks.md#indexed-c-stock-counts-2026-12-28) reduced quantity visits from 100,000 to 1,000 after New Order. Four-worker C gained 5.83%. On CPUs 44–47 the two seeds reached 993,782 and 976,173 requests/s versus 671,420 and 675,342 for unchanged prepared SQL. SQL 19 still makes 100 packed scans per seed.
- [Borrowing prepared reads](oracle-rust-benchmarks.md#borrowed-prepared-reads-2026-12-28) removed 1.83 MB of linker-visible copies per trace. One worker gained 1.69% over two identical controls. The four-worker result varied by placement. On CPUs 44–47 SQL reached 682,025 and 675,966 requests/s, trailing indexed C by 1.34× and 1.39×. [Grouping four workers within L3](oracle-rust-benchmarks.md#four-workers-and-shared-l3-placement) gained 12–13% compared with splitting the same cores across caches on this machine.
- Standard `CURSOR q IS SELECT ...` declarations now work in native anonymous blocks and stored procedures. The cursor recovery test verifies that an acknowledged task update survives a primary kill and an unfinished update is discarded. See the [PL/SQL gaps](oracle-rust-plsql-gaps.md) and [release comparison](oracle-rust-benchmarks.md#standard-cursor-declarations-2026-12-28). Four workers on CPUs 44–47 reached 665,258 and 678,263 requests/s.
- The [durable compound query fix](oracle-rust-benchmarks.md#durable-compound-queries-2026-12-28) restores compatibility with cab47a5. See the [19 warehouse SQL shapes](tests/benchmark/tpcc/warehouse-sql.md) for the exact workload. The corrected release reached 676,484 and 665,893 requests/s with four workers on CPUs 44–47. Indexed Clang led by 1.42× on both traces. The NUMA guest and single-container crash checks passed.
- [Source-column ordering](oracle-rust-benchmarks.md#sorting-on-source-columns-2026-12-28) lets the native sorter use a source key without widening the reply. I11 and I18 are resolved for columns. A trailing ORDER BY now applies to the combined set. Avoid the intermediate build 08b8e8f because its Compound layout breaks prior catalogs. The corrected version preserves the original fields. Upgrade both members together before persisting a view or routine using the new QueryTail variant. The prepared comparison was flat at −0.05% over 180 pairs. At four workers on CPUs 44–47 SQL reached 661,482 and 672,838 requests/s, trailing indexed C by 1.44× and 1.42×.
- [Checked grid construction](oracle-rust-benchmarks.md#checked-grid-construction-2026-12-28) reduced warm two-key build time by 3.82–7.49% in both link orders. Prepared SQL reached 676,177 and 664,959 requests/s at four workers on CPUs 44–47. Indexed Clang led by 1.30× and 1.31×. The +0.16% overall change was within timing variation.
- [Local shared memory](oracle-rust-benchmarks.md#shared-memory-between-client-and-service) reduced median paired latency by 33–66% for 96 KB to 1.54 MB on this build. The Rust client reads the mapping in place. After a primary kill both recovered snapshots needed just an eight-byte socket header for the mapped response.
- [Reusing gathered index keys](oracle-rust-benchmarks.md#reusing-gathered-index-keys-2026-12-28) avoids three table rereads per trace. The affected builds took 25.89% less combined time in matched diagnostics. In the four-way release comparison on CPUs 44–47, prepared SQL reached 673,834 and 667,726 requests/s. Indexed Clang led by 1.42× and 1.41×. These are in-memory warehouse replays with preparation timed separately.
- [Scoped worker indexes](oracle-rust-benchmarks.md#scoped-worker-indexes-2026-12-28) remove 1,900 weak-reference drop and refresh pairs per trace in strictly prepared write groups. The HA service still uses version tracking for general batches. External snapshots retain copy-on-write protection on both paths.
- [Native mutation loop](oracle-rust-benchmarks.md#native-mutation-loop-2026-12-28) reduced calls from 11,500 to 3,500 on each trace. Prepared point and full updates took 5–6% less time in focused controls. End-to-end warehouse throughput remained within the variation between identical binaries. Indexed Clang still led by 1.46× and 1.51× at four workers on CPUs 44–47. I16 tracks a driver-dependent projection slowdown.
- [Rust clients](README.md#borrow-replies-in-a-rust-application) can process mapped replies inside a callback. The unsafe constructor requires a trusted service. On two CPU pairs, 96 KB to 1.54 MB results took [31.9–65.4% less time](oracle-rust-benchmarks.md#in-place-rust-client-2026-12-28) than receiving the same bytes into a reused socket buffer. The final server copy still protects transaction visibility.
- [Grouped publication](oracle-rust-benchmarks.md#grouped-durable-publication-2026-12-28) overlaps the private marker sync on established replica slots. Throughput rose 25.48% at the median of 12 matched durable workloads. Recovery matched after all 24 primary kills, promotions and cold restarts. Allow up to eleven files and ten helpers per sync group. I27 still tracks storage variability.
- The default local database now runs entirely in RAM. Use `--sql` for a volatile SQL session and `-d` for legacy JSON compatibility. The working set, query intermediates and concurrent snapshots must fit in memory. Individual statements remain single-threaded. The Rust batch API and `--connect DIR --batch-workers N` compile independent table-local work into native programs for up to 64 workers. See [the measurements and eligibility limits](oracle-rust-benchmarks.md#atomic-parallel-sql-batches).
- For durable transactions run `--ha DIR --member 0` and `--ha DIR --member 1` against one private, shared local directory. Use `--connect DIR` per client. The primary serves concurrent serializable snapshots, synchronously publishes two copies of changed data and rejects stale writers. A warm standby reconciles the committed generation before serving. Failover handles process and container death on one Linux host. Losing the host or the shared directory is outside this design.
- The Linux x86-64 JIT now runs the supported SQL and PL/SQL surface. Generated code calls typed runtime operations. Syntax is parsed, bound and lowered before execution. The old scalar and procedural interpreters have been removed. See [native execution](README.md#native-execution) and [remaining language gaps](oracle-rust-plsql-gaps.md).
- [Bound numeric inputs](oracle-rust-benchmarks.md#bound-numeric-inputs-2026-12-28) distinguish ROWNUM from an absent column at bind time. Prepared execution gained 1.08% in 180 pairs. On CPUs 44–47, four workers reached 658,223 and 646,644 requests/s on the two seeds. Indexed C led by 1.41× and 1.40×. The standard first-use projection improved 2.11% but the narrower driver lost 4.61%. I16 remains open.
- [Local delivery on this build](oracle-rust-benchmarks.md#mapped-replies-with-bound-inputs) favored the existing reusable mapping in all 288 eligible pairs. Median paired latency fell 16–27% against ordinary sockets. Small replies stayed inline.
- [Consecutive pair indexes](oracle-rust-benchmarks.md#consecutive-pair-indexes-2026-12-28) removed 88,008 execution allocation bytes from each frozen trace. Prepared SQL gained 3.27% across 180 pairs. On CPUs 44–47 the two seeds reached 648,828 and 647,908 requests/s, trailing indexed C by 1.45× and 1.47×. Full-table projection still needs work under I16. Independently committed workloads reached 38.62–46.46 requests/s. I27 remains open.
- [Local shared replies](oracle-rust-benchmarks.md#client-timing-with-consecutive-indexes) cut median paired latency by 13.34–23.68% for the three eligible sizes. Separate readers kept distinct 64-row and 65-row views across a primary kill. Restart recovered the committed key change and discarded 65 uncommitted updates. The Linux client reads the result in place. One server copy remains.
- [Compact expressions](oracle-rust-benchmarks.md#compact-prepared-expressions-2026-12-27) reduced binding bytes by 8.3–8.4%. Four-worker SQL reached 638,823 and 610,899 requests/s on CPUs 44–47. Indexed C retained a 1.47× and 1.54× lead. I28 remains open after the balanced three-version comparison.
- [Worker storage for UPDATE](oracle-rust-benchmarks.md#worker-storage-for-prepared-update-2026-12-27) keeps the point fixture at 41 frees from 64 through 1,024 statements. On CPUs 44–47, prepared SQL reached 628,735 and 599,529 requests/s. Indexed C led by 1.50× on both traces. The paired change across all placements was +0.33%.
- Run `bash tests/benchmark/tpcc/durable.sh DIR --check-shared` after generating a verified trace. The [client receive check](oracle-rust-benchmarks.md#warehouse-reply-bytes-after-recovery) verified a 4 MB batch on both seeds with only an eight-byte socket header after setup. Earlier [in-place client measurements](oracle-rust-benchmarks.md#client-timing-after-compacting-expressions) show 287 wins in 288 eligible comparisons. One server copy remains.
- I25 rejects missing UPDATE and INSERT destinations before running the write, including untouched multitable branches. [Prepared results after both fixes](oracle-rust-benchmarks.md#prepared-writes-and-query-scope-2026-12-27) reached 635,374 and 622,463 requests/s on CPUs 44–47. Indexed Clang retained a 1.51× and 1.49× lead.
- I26 isolates WITH definitions, inline tables and views from the transaction catalog. Prior versions could lose a table when a same-name query preceded an unrelated committed write. The fix prevents future damage. Check existing snapshots against backups if this pattern was used.
- I22 validates MERGE target owners and columns before scanning. I23 preserves quoted read columns, including literal dots and joined projection aliases. The [earlier local-client comparison](oracle-rust-benchmarks.md#quoted-projections-and-local-clients-2026-12-27) found that sealed shared memory won 284 of 288 eligible pairs. The ordinary socket still handles replies below 64 KiB. A trusted in-place reader avoids the payload receive buffer. One server copy remains.
- [Direct staging of prepared updates](oracle-rust-benchmarks.md#direct-staging-of-prepared-updates-2026-12-27) raised the median paired rate by 6.51% across two traces. Four workers on CPUs 44–47 reached 588,249 and 585,540 requests/s. Indexed C still led by 1.67× and 1.51×. The mapped client won 273 of 288 large-reply pairs. Its median latency fell by 16.7–21.5%.
- [Binding write constraints by table](oracle-rust-benchmarks.md#binding-write-constraints-by-table-2026-12-27) removed 51,000 repeated STOCK schema visits during execution on each trace. Prepared SQL improved 4.95% in 180 pairs. Four workers on CPUs 44–47 reached 569–580 thousand requests/s against 916–943 thousand for indexed Clang. Live uniqueness and rollback checks remain in the execution interval.
- [Single-query projection](oracle-rust-benchmarks.md#single-query-projection-and-mapped-replies-2026-12-27) writes native results directly to private text storage. At 1,024 rows this cut allocations from 2,062 to 11 per query. The shared client consumed the 1.54 MB reply 18.5–36.5% faster than the ordinary socket client in paired direct tests. A final server copy still protects publication. The CLI pipe path has different costs.
- [Reusing verified order](oracle-rust-benchmarks.md#reusing-verified-order-within-an-index-2026-12-27) removed about 90% of positions submitted to numeric ordering checks on the mixed traces. Both native filters and all transaction results matched. Prepared SQL gained 2.29% across 180 pairs. Four workers on CPUs 44–47 reached 550–554 thousand requests/s. Indexed Clang C remained 1.68–1.77 times as fast. The other placement remains noisy.
- I20 fixed explicit transaction entry for standalone SQL and commented starts for HA. A bare BEGIN now opens a snapshot. Use a complete one-line block for PL/SQL. With legacy -d, reopening after killing a process during an open write retained only committed rows in the test. Continue to use HA for durable service.
- [Small paired probes](oracle-rust-benchmarks.md#small-paired-equality-probes-2026-12-27) reduced the 300 district updates from 3,000 predicate visits to 300. Balanced repeats improved median prepared throughput by 3.20%, 3.75% and 2.15% for one, two and four workers. The four-worker run on CPUs 2–5 was inconclusive. Indexed C still delivered 1.72–1.83 times the prepared SQL rate on CPUs 44–47 in the mixed comparison.
- [Replica directory synchronization](oracle-rust-benchmarks.md#replica-directory-synchronization-2026-12-27) cut replica directory syncs from 800 to 10 per 400 commits on both datasets. Every changed file still syncs. Four-client runs reached 45.33 and 45.72 requests/s with zero retries. In alternating NewOrder trials with a standby, median paired latency improved by 1.3% and 3.2%. Keep the directory private to the service. The first publication after election and every new slot creation require both directory syncs.
- [Bounded append publication](oracle-rust-benchmarks.md#bounded-append-publication-2026-12-27) cut first-NewOrder file writes by 92.8% on both seeds. Four-client durable runs reached 44.51 and 41.02 requests/s with no retries. Tail latency moved in opposite directions. Back up and upgrade both members together. Older binaries reject the OR02 catalog used by appended tables. The new release reads OR01 and writes standalone full OR01 backups.
- [Autocommit writer admission](oracle-rust-benchmarks.md#autocommit-writer-admission-2026-12-27) queues writing batches and standalone INSERT, UPDATE, DELETE and MERGE before snapshot selection. Both durable four-client workloads had zero retries, down from 771 and 845. The 99th percentile fell to 158 and 246 ms. Median latency increased and throughput was mixed. Explicit transactions retain their original snapshot and may still fail with ORA-08177.
- [Inline numeric dispatch](oracle-rust-benchmarks.md#inline-numeric-dispatch-and-local-client-verification-2026-12-27) recovered the preceding projection slowdown. On CPUs 44–47 four-worker SQL ran 514,793 and 517,448 mixed requests/s versus 948,723 and 940,187 for indexed C. The separate balanced repeat improved 1.87% overall at four workers. One cross-cache placement split evenly. The [direct shared-memory retest](oracle-rust-benchmarks.md#direct-shared-memory-client) won all 90 eligible pairs.
- [Shared native expressions](oracle-rust-benchmarks.md#private-arguments-for-shared-native-expressions-2026-12-27) keep common operands inline. Prepared SQL improved in 359 of 360 balanced pairs versus 20c2ace, gaining 16.80%, 8.29% and 21.99% at one, two and four workers. In the comparison on CPUs 44–47, four-worker SQL reached 499,422 and 508,128 mixed requests/s versus 958,479 and 939,914 for indexed C. Full-table projections slowed by 11–13% in separate controls. See I16.
- [Cold two-key indexes](oracle-rust-benchmarks.md#cold-two-key-index-reads-2026-12-27) prefetch the first key eight rows ahead on x86-64. Versus 0fc54f4 the balanced prepared repeat improved 4.09%, 5.18% and 0.95% at one, two and four workers. On CPUs 44–47 the four-way benchmark reached 415,344 and 419,390 mixed SQL requests/s on the two seeds. Indexed C reached 933,416 and 922,516. See the full table for the slower placement and timing boundaries.
- [Worker-local index lifetime](oracle-rust-benchmarks.md#worker-local-index-lifetime-2026-12-27) removes temporary version tokens on hits. The balanced repeat gained 3.21% and 2.65% at one and two workers. At four workers the change was inconclusive. The four-way comparison reached 400,169–413,381 prepared mixed requests/s versus 716,314–968,487 for indexed Clang C. Compilation and replicated commits are outside the execution clock.
- [Fused direct projections](oracle-rust-benchmarks.md#fused-unordered-projection-2026-12-27) write unordered hits immediately without gathering row positions. The two four-worker repeats on CPUs 2–5 reached 401,819 and 405,970 prepared mixed requests/s. Indexed C reached 737,465 and 732,960. Warm wide projection used less scratch but took longer. See I15 and I16.
- [Linux shared replies](README.md#shared-local-replies-on-linux) are opt-in on both ends. For a 384,084-byte response, processing the mapping in place cut median paired elapsed time by 14–28%. Large file output also improved. For a pipe use the normal stream, which can splice the data. The server still makes one copy into the connection's slot.
- The current test inventory includes 120 library tests and 89 integration tests including opt-in placement, warehouse recovery and [publication failure tests](README.md#publication-failure-test). See [the test inventory](end-to-end-tests.md) and [the engineering log](history-oracle-rust.md). The TNS listener still only accepts CONNECT. Use the Unix socket client for SQL.
- The [guest power loss test](README.md#guest-power-loss-test) reopens a private ext4 image after three abrupt VM stops. It checks an open transaction, a blocked publication and an acknowledged commit. Physical media power loss is untested.
- The physical test host exposes one NUMA node. Docker also ran inside an isolated Linux VM with two virtual NUMA nodes, one per container. This tests placement and failure behavior. The single-worker and parallel benchmark results are for volatile execution and do not measure replicated commit latency or hardware NUMA scaling.

- Use `--backup DIR --to NEW` to copy a committed generation and `--restore BACKUP --to NEW` to create a fresh database. The destination must not exist. See [backup and recovery](README.md#back-up-and-restore-a-committed-generation).
- HA defaults to a 64 MiB successful reply limit per request. Set `ORACLE_MAX_REPLY_BYTES` on both members. Results over the limit abort the transaction before publication. An explicit transaction requires `ROLLBACK` before reuse. See [the byte budget and exclusions](README.md#limit-concurrent-ha-work).
- Production qualification is open. The HA service trusts local clients, keeps changed tables in full and has a single publication point. See [session and worker limits](README.md#limit-concurrent-ha-work). Host loss, per-query memory budgets, full Oracle compatibility and sustained multi-socket measurements remain open.

- Use [fully prepared execution](oracle-rust-benchmarks.md#fully-prepared-execution-2026-12-27) for the Clang comparison. After [compact numeric indexing](oracle-rust-benchmarks.md#numeric-equality-layouts-2026-12-27), the two seeds reached 253,738 and 237,607 mixed operations/s for four SQL workers. Indexed C was 2.79× and 2.93× faster including thread launch and join. The plan is single-use. Parsing and native compilation complete before the timer.
- [Exclusive table writes](oracle-rust-benchmarks.md#exclusive-table-writes-2026-12-27) removed 1,900 allocation requests in four-worker execution. Those two traces reached 250,107 and 253,153 mixed operations/s. The paired timing changes were small and inconsistent.
- [Affected-row replies](oracle-rust-benchmarks.md#affected-row-replies-2026-12-27) saved 2,300 growth requests per warehouse run. The four-worker results at that step were 267,759 and 268,985 mixed operations/s. Indexed Clang C remained 2.80× and 2.67× faster.
- [Embedded SELECT output](oracle-rust-benchmarks.md#embedded-result-writers-2026-12-27) avoids unnecessary reply budget checks. The two four-worker medians were 241,664 and 232,679 mixed operations/s for prepared SQL. Indexed Clang C reached 725,013 and 709,989. The paired SQL change varied by seed. All SQL preparation and native code publication finished before execution.
- [Ordered equality groups](oracle-rust-benchmarks.md#ordered-equality-groups-2026-12-27) let native FETCH FIRST 1 stop at the first match after proving the current order. Four-worker prepared SQL reached 280,415 and 274,545 mixed operations/s, up 9.20% and 13.28% in paired measurements. Indexed C was 2.55× faster on both seeds.
- [Integer result conversion](oracle-rust-benchmarks.md#integer-result-conversion-2026-12-27) brought four-worker prepared execution to 281,949 and 282,316 mixed operations/s. The corresponding indexed C rates were 708,332 and 733,510. This uses the adapted volatile trace, not an audited TPC-C run.
- [Dense pairs](oracle-rust-benchmarks.md#dense-two-column-equality-groups-2026-12-27) reduced ORDER_LINE and CUSTOMER candidate counts by 90%. The original four-worker comparison was mixed. Interleaved reruns on two CPU sets gave 337,411–342,016 prepared operations/s and 18.28–20.51% paired gains. Indexed C remained faster. The initial index build and production resource limits remain open.
- Strict preparation now accepts explicit signs on numeric INSERT literals. The [I14 fix](oracle-rust-issues.md#i14--adjacent-large-integers-compare-equal-in-sql-m39ab) keeps large integer inputs exact through native comparison, ordering, UPDATE and projection. Decimal arithmetic is still binary64. Review writes from earlier builds if affected.
- The [durable workload](oracle-rust-benchmarks.md#independent-durable-transactions-2026-12-27) verified 400 independent commits and 200 read requests at each of 1, 2 and 4 clients on both seeds. All six tests recovered generation 402 after two process kills. After [overlapping file syncs](oracle-rust-benchmarks.md#bounded-file-synchronization-2026-12-27), 40 paired NewOrders had a median latency of 42.74 ms, down from 114.44 ms. Writer conflicts still limit throughput. Compare hand-coded C only against fully prepared SQL execution.

- [Row-cost profiling](oracle-rust-benchmarks.md#m39k--where-the-resident-workload-spends-time) separates allocation, syscall and timing runs. [Direct result formatting](oracle-rust-benchmarks.md#m39l--direct-result-formatting) reduced execution allocation requests by 25% and improved single-worker performance. Four-worker results varied by seed.

- [Typed assignment and filter reuse](oracle-rust-benchmarks.md#m39n--parameterized-typed-assignments-and-ordered-filters) reduced executable publications during execution from 207 to 9. Four workers reached 136–150 thousand mixed operations/s during execution and about 34 thousand including preparation.

## Original handoff at bc6a05a

Date: 2026-12-27 · Author: Larry Kim · Repo: `$HOME/projs/oracle-rust`
· HEAD: `bc6a05a` · State: 56/56 tests green (`cargo test --release --lib`)

## Summary

`oracle-rust` is a from-scratch Rust reimplementation of the Oracle
Database 23ai server surface, derived by reverse-engineering the free
23ai Linux binary (522 MB, symbol-rich, not stripped) with REA and
packet captures. It is a working single-user SQL + PL/SQL engine with
MLIR lowering and native x86-64 code generation, plus TPC-H/TPC-C
benchmark harnesses. It is **not** a drop-in Oracle replacement: real
`sqlplus` wire interop is no longer a requirement (goal change
2026-12-28 — see note above), there is no concurrency, and storage is a
flat file store. The honest picture is below; nothing in this document
is a benchmark claim beyond what the harnesses actually measured.

## What was delivered

- **Server**: TCP listener (default 1521), TTC/TNS framing, client-first
  CONNECT handling, auth with bad-credential errors, `db.json` +
  `journal.json` persistence, COMMIT/ROLLBACK, restart persistence.
- **SQL engine**: hand-written lexer/parser/executor — DDL (tables,
  indexes, views, sequences, synonyms, types), DML (INSERT/UPDATE/
  DELETE/MERGE, INSERT ALL/FIRST, UPDATE ... FROM, DELETE ... USING),
  SELECT with joins (ON/USING/NATURAL), set operators, subqueries/CTEs,
  window functions, GROUPING SETS/ROLLUP/CUBE, CONNECT BY, PIVOT/UNPIVOT,
  SAMPLE, LATERAL/TABLE(), limited MODEL, transactions. 56 unit tests.
- **PL/SQL**: anonymous blocks, procedures/functions, cursors,
  exceptions, CASE; numeric blocks compile to native x86-64 via a
  PL/SQL MIR with exact interpreter fallback.
- **Code generation**: SQL and PL/SQL expressions share one MLIR
  lowering (`src/mlir.rs`); numeric/boolean expressions and numeric
  PL/SQL blocks emit native x86-64 machine code (`src/codegen.rs`,
  `src/plsql_mir.rs`, `src/plsql_codegen.rs`).
- **Benchmarks**: TPC-H Q1/Q5/Q6/Q12/Q22 and TPC-C (5 transaction
  types × 600 runs) harnesses, re-measured after the M17 feature wave.

## Verification evidence

| Check | Result |
|-------|--------|
| `cargo test --release --lib` | 56/56 green |
| TPC-H (Q1/Q5/Q6/Q12/Q22) | all ok; sum of medians ≈ 2,163 ms |
| TPC-C | 600/600 succeeded; 7.91 txn/s (single-threaded) |
| Raw TTC client round-trip | login → ACK, query → result packet |
| Real `sqlplus` | not required — goal change 2026-12-28 (I1 withdrawn) |

Benchmark caveats (read before quoting): teaching-clone harnesses, not
canonical TPC runs. Joins are nested-loop (TPC-H Q5 alone is ≈1.9 s of
the 2.16 s total); dates are ISO text; money is DECIMAL; fact tables
carry no PK/FK constraints; TPC-C transactions are plain SQL statement
sequences (no stored procedures, no BEGIN/COMMIT wrapping). Full
adaptation lists: `work/tpch/results.md`, `work/tpcc/results.md`.

## Architecture (one paragraph)

`src/main.rs` (CLI) → `src/net.rs` (listener/session) → `src/ttc.rs`
(packet framing) → `src/sql/` (lexer, recursive-descent parser, AST,
executor) over `src/store.rs` (file store). SELECT execution goes
through the MLIR-style pipeline in `src/mlir.rs`; PL/SQL (`src/sql/plsql.rs`)
lowers statements to `src/plsql_mir.rs` and emits x86-64 via
`src/plsql_codegen.rs`, falling back to the interpreter for anything
uncompilable. Dependencies: `libc`, `regex`, and `sqlparser` (test-only).
~9,700 lines of Rust.

## Blockers and known limitations

1. **`sqlplus` interop — DROPPED (goal change 2026-12-28).** Both TNS
   packet checksums and the ACCEPT response body were solved by
   reverse-engineering `libclntsh`; the client fails at `ORA-12561`
   inside its own `nsevSetNT` event-state setup during CONNECT
   processing. No fix is required: compatibility is sustained at the
   SQL/PL/SQL language level. Issue I1 withdrawn; M18 cancelled.
2. **Single-user, no locking.** `FOR UPDATE` is a parsed no-op;
   commits happen per statement. Multi-user use needs a locking design
   (proposed M22).
3. **Storage simplifications.** Dates are ISO text (I4); indexes are
   metadata only and table-level constraints do not survive reload (I5);
   the store scanner is not fuzz-tested (I3).
4. **PL/SQL depth.** Packages, records/collections, dynamic SQL, and
   parameterized cursors are deferred (I7). Unknown scalar functions
   still silently return NULL instead of `ORA-00904` (I8).

## Decisions needed from the CTO

- **Language-compatibility priority:** fund SQL/PL/SQL surface depth
  next (M19 real date type, M20 indexes, M21 PL/SQL packages — issues
  I4/I5/I7) or resident/HA execution work? Wire interop is off the
  table under the 2026-12-28 goal change.
- **Concurrency scope:** is a locking/transaction-isolation design
  (M22) in scope for this project, or does single-user remain the
  product definition?
- **Benchmark credibility:** should the TPC harnesses be hardened toward
  canonical TPC-H/TPC-C (constraints, transactions, larger scale), or
  kept as teaching-clone evidence?

## How to build and verify

```bash
cd $HOME/projs/oracle-rust
cargo test --release --lib        # expect 56/56
cargo build --release
./target/release/oracle -l 1521 -d work/dbms-data   # start server
```

## Documentation map

- [Native SQL and TPC-H implementation prompt](docs/sql-native-tpch-handoff-prompt.md)
- `oracle-rust-req.md` — requirements and fulfilment state
- `oracle-rust-plan.md` — milestone table (M0–M17f, bench) + proposed M19–M23 (M18 dropped)
- `oracle-rust-issues.md` — open issues with reproduce/root cause/solution
- `oracle-rust-exp.md` — RE evidence, pitfalls, M9 wire-format findings
- `oracle-rust-review.md` — mental-trace review ledger per milestone
- `oracle-rust-sql-gaps.md` / `oracle-rust-plsql-gaps.md` — feature-gap audits
- `history-oracle-rust.md` — dated worklog; `AGENTS.md` — working rules
