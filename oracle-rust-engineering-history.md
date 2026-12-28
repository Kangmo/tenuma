# Oracle Rust engineering history and next steps

**28 December 2026 · Linux x86-64 · resident SQL and PL/SQL**

The database keeps live tables and query state in RAM. The embedded engine supports a volatile session and an optional standalone file. The HA service adds durable generations, a fenced writer and a standby. Use HA for crash recovery. A single host and shared storage remain common points of failure.

## What changed in the latest build

The implementation is in `4a626ba` and its review is in `2ae6557`. The [operating guide](README.md) covers startup, placement, recovery and upgrade precautions. The [prioritized work list](#what-to-do-next-in-order) starts with independent durable commits.

A restart used to discard table keys, checks and defaults in a standalone database. That let the next process insert an orphan, delete its parent, duplicate a composite primary key and violate a CHECK. The old reader also split quoted UTF-8 strings on punctuation. A second defect affected the memory and HA engines. A column rename could leave a foreign key with no matching column. The row validator skipped the check.

- Version 1 of the standalone table record stores typed columns, default expressions, column and table checks, unique sets, primary keys and foreign keys. Ordered tables and primitive JSON rows remain readable. Load stages the database and optional journal before publishing either. Malformed inputs stop startup before SQL or listener initialization.
- A shared resolver checks key columns, duplicate components and reference widths, even on empty tables. The publication scan resolves each foreign key once and reuses the column positions for every child. A NULL component still exempts a valid nullable key from its parent lookup. DDL that would leave a broken key is rejected. Rename propagation is outside this change.
- Legacy three- and four-field column arrays still load. Back up before writing with this release. Restore omitted declarations from authoritative DDL and reconcile old data first. Old binaries cannot safely read the upgraded schema. Session-only objects stay outside standalone files. HA retains its binary format.

## Throughput and how to read it

The [19 SQL shapes and literal examples](tests/benchmark/tpcc/warehouse-sql.md) implement a local TPC-C-style trace. Each seed has 600 requests across nine tables, with 200 New Order and 100 each of Payment, Order Status, Delivery and Stock Level. A runs 4,851 statements and B runs 4,852. This workload has no audited tpmC score. The analytical smoke test covers adapted TPC-H Q1, Q5, Q6, Q12 and Q22. Published vendor measurements have different scales, hardware and durability rules. See the [vendor evidence and caveats](oracle-rust-benchmarks.md#published-vendor-results).

[SQL replay](tests/benchmark/tpcc/replay.rs) loads the fixture, parses and prepares all statements, checks that every statement is prebound and then times execution into reusable replies. Execution includes worker launch, index construction, validation, rollback support, text formatting and ordering. The single-use plan does no warm-up write. [Clang](tests/benchmark/tpcc/reference.sh) builds the [pthread reference](tests/benchmark/tpcc/reference.c) with -O3, native CPU tuning, full LLVM LTO and profile feedback. C schedules dependencies and builds initial indexes before timing. It uses typed results and integer cents and omits SQL formatting and undo. Neither run includes durable publication. Every run checks reads and final state. SQL also checks exact reply bytes.

Latest medians on CPU 44, CPUs 44–45 and CPUs 44–47. Each cell uses 15 runs. Both placements and the paired controls appear in the [full results](oracle-rust-benchmarks.md#standalone-restart-and-key-binding-2026-12-28).

| Trace | Workers | SQL prepare ms | Execute ms | SQL req/s | Scan C req/s | Indexed C req/s | Indexed C / SQL |
|---|---:|---:|---:|---:|---:|---:|---:|
| A | 1 | 22.849 | 2.034 | 294,985 | 227,494 | 1,362,782 | 4.62× |
| A | 2 | 16.583 | 1.508 | 397,894 | 318,153 | 1,103,714 | 2.77× |
| A | 4 | 11.532 | 0.849 | 707,095 | 336,267 | 992,713 | 1.40× |
| B | 1 | 22.514 | 2.042 | 293,809 | 222,593 | 1,368,825 | 4.66× |
| B | 2 | 16.149 | 1.510 | 397,276 | 344,960 | 1,133,502 | 2.85× |
| B | 4 | 11.384 | 0.844 | 711,302 | 331,584 | 952,847 | 1.34× |

Across all 180 paired observations SQL rose 0.65% at the median. A further 432 executions used duplicate copies of the preceding release to measure variability. The four-worker change of +1.46% was within their 3.80% spread. The warehouse workload exercises no foreign keys, so these results measure regression risk. A separate allocation experiment isolates reference validation.

### How the comparison evolved

| Stage | Observation | Decision |
|---|---|---|
| Early SQL driver | The median rose from 7,537 to 11,208 requests/s with native kernels. Five analytical queries took 7.881 and 7.859 ms. | Keep these end-to-end figures separate from prepared timings. |
| Same-host embedded comparison | Native SQL reached 10,433 requests/s, SQLite in memory 2,677 and indexed SQLite 16,126. | Report index policy and the actual driver for every comparison. |
| First fully prepared comparison | Four workers on CPUs 2–5 reached 168,273 and 152,228 requests/s. Indexed C reached 707,754 and 700,158. | Exclude parsing and code generation on every subsequent SQL timing. Keep preparation visible. |
| Initial execution profile | The earlier four-worker measurement counted 53,710 allocations, 12,767 reallocations, 961 syscall entries and 207 transitions to executable pages. | Separate parse, bind and execution, publish code before execution, then profile copies and allocation counts independently. |
| Later hot paths | A keyed single-row warehouse fixture fell from 912 to 12 allocations. The complete one-worker trace fell from 1,744 to 844. | Reuse bound offsets, avoid full-row clones and keep undo data for rollback. Check a whole trace before accepting a microbenchmark gain. |
| Previous reference fix | Four-worker SQL on CPUs 44–47 reached 704,537 and 705,466 versus 988,385 and 959,960 indexed C. One-worker controls showed a 1.62% decline. | Track I43 with paired controls across the same masks and seeds. |

The [benchmark ledger](oracle-rust-benchmarks.md) records the intervening runs, including regressions and discarded experiments. Different CPU placements, compiler revisions, output contracts and timing boundaries prevent interpreting the rows above as a single speedup series.

## Implementation and bug-fix timeline

### 22–23 December · server and relational foundation

The Rust server started with TTC framing, authentication, a local file store, an Oracle dialect parser, relational lowering and a TCP listener. Multi-table execution acquired ON predicates and a native join differential test. Work on the TNS handshake established packet checksums and the response layout. The language compatibility target now excludes SQL*Plus wire interoperability. SQL coverage expanded to grouping, joins, dates and set operations.

### 24–26 December · SQL semantics and the first compiler

The listener added both TNS checksums. The SQL engine replaced silent empty results in several expression paths and added CASE, CAST, bind variables, quoted identifiers, scalar functions, nested queries, derived tables and CTEs. It added windows, pagination, MERGE, INSERT SELECT, composite joins, constraints, aggregate variants, nullable comparisons, DDL, views, savepoints, sequences and RETURNING. Some compatibility statements only parse or acknowledge the command.

PL/SQL introduced blocks, procedures, functions, parameters, explicit cursors, exceptions, loops and nested scopes. Historical expression lowering first had an interpreter, followed by native numeric and boolean code generation. The later native pipeline superseded that execution route.

### 27 December · native execution, NUMA and durable transactions

- **SQL and PL/SQL.** The compiler added native procedural branches, CASE, mixed typed expressions, handler transfers, cursor operations and staged statements. Fixes covered a loop fall-through, scope leakage, math operand preservation, bad literals, UTF-8 and adjacent integers above 2^53. Native entry points call Rust operations for storage and relational work. The engine bounds retained executable mappings. Keep direct arithmetic kernels distinct from generated calls into the runtime when evaluating coverage.
- **Relational features.** Multi-table INSERT, UPDATE FROM, DELETE USING, grouping sets, hierarchy queries, pivots, synonyms, type registration, regression aggregates, lateral queries and a limited MODEL surface joined the engine. The [SQL coverage ledger](oracle-rust-sql-gaps.md) and [PL/SQL ledger](oracle-rust-plsql-gaps.md) list omissions.
- **Memory placement.** Volatile sessions avoid file serialization. Linux auto, inherited, interleaved and explicit node policies select where future allocations land. CPU masks constrain workers. Docker tests place one member per node. Versioned tables share unchanged snapshots. Lookup lifetimes follow the table version, so rollback and key edits invalidate stale positions.
- **Scans and joins.** Ordered equality buckets, borrowed hits, streaming projections, packed counts, direct aggregates, compact integer offsets, two-column grids and early first-row exits reduced row visits and copies. The optimizer keeps materialization for operators that require complete inputs.
- **Parallel execution.** The exported workload made SQL and C comparable on the same starting rows. Independent table groups run on scoped workers. Parse and compilation moved ahead of execution. Updates journal displaced cells, retain original values for simultaneous assignments and undo in reverse order. Keys shown to be unchanged avoid redundant uniqueness scans.
- **Replies and transport.** Direct numeric formatting, one worker buffer per group, ordered borrowed spans and gather writes reduced allocation and intermediate copies. Unix clients can negotiate a bounded shared mapping, acknowledge its use and fall back to socket delivery. A scoped Rust interface can consume results in place. A server copy remains. Network receive alternatives were assessed separately.
- **Recovery.** Durable publication introduced a fenced primary, standby, serialized writer admission, stable reader snapshots, checksummed replicas, a committed generation marker and cold restart. Tests expanded to single-process death, takeover, failback, restored backups, failed barriers, interrupted append chains and forced guest resets. Later work overlapped file synchronization, reused proven directory entries and bounded append suffixes. Session, worker and reply limits reject excess work before publication.
- **Correctness under optimization.** Bare BEGIN now opens a transaction. MERGE and named writes validate destinations before consuming input. Quoted read columns bind to the intended owner. Query-local relations cannot replace a stored table. Writer admission precedes snapshot selection. Read and update tests cover stale indexes, mixed NULLs, savepoints and statement failure.

### 28 December · reducing execution costs and protecting catalog integrity

Consecutive positions became ranges. Numeric input kinds were bound ahead of the scan. Prepared workers reused assignment buffers, released finished indexes and borrowed read plans. Index construction reused checked coordinates and gathered first keys. A dispatch experiment that failed the comparison was dropped. The grouped replication path overlapped private marker synchronization with the final replica group.

Ordering fixes separated hidden sort columns from visible projections. A binary-layout regression in compound queries acquired an upgrade fixture. Standard cursor declarations now feed the existing native cursor operations. The indexed C reference collects stock thresholds in one pass. Generated SQL uses prefix counts where the data permits. Pending-order predicates reject NULLs early. In-place mutation and the one-row warehouse optimization reduced copying without discarding rollback state.

The first reference fix rejected orphaning parent writes at local publication and HA commit. The current work closes the standalone restart gap and the invalid-column bypass described above. The detailed [issue register](oracle-rust-issues.md), [experience log](oracle-rust-exp.md), [code reviews](code-review.md) and [work log](history-oracle-rust.md) retain reproduction steps and earlier decisions. The [PL/SQL work log](history-plsql.md) records the compiler work separately.

## Current verification and retention

All 288 debug tests passed. Both debug and optimized live shells reopened the same schema and rejected seven bad statements without changing the saved bytes. The tests also cover an invalid local key, corrupt journal, unsupported version, exact wide integers, subnormal floats, quoted legacy data and rollback of unfinished work. Both builds matched 864 NULL-filter permutations and 800 ordering cases. The warehouse checks completed 720 matched executions and the 432 duplicate controls.

The release suite passed 288 tests. Explicit kernel placement, publication fault injection and old/current HA catalog exchange passed separately. Docker pinned its single physical-node member to node 0, CPUs 1 and 65. After SIGKILL the cold member returned generation 9, warehouse ID 9 and total 125. The private ID 2 and total 130 disappeared. The repaired foreign key survived. Four socket and mapped batches matched every reply and nine recovered tables. A separate two-node guest verified one member per virtual node, promotion, rejoin, failback and cold restart. Forced guest resets covered open transactions, staged writes and acknowledged commits on new and reused slots. Physical cross-node locality remains untested.

At 8,192 children, [commit validation](oracle-rust-benchmarks.md#allocations-for-a-composite-reference-at-commit) fell from 16,384 allocations with explicit parent columns and 40,960 with an implicit composite key to **one 32-byte allocation** for either form. The test also detected an invalid final child at every size. Parent search is still linear. The full warehouse trace used 844 allocations on one worker and 873 on four. The five adapted analytical queries completed in 8.097 ms summed medians.

With 400 separately durable writes and 200 reads per run, the [HA driver](oracle-rust-benchmarks.md#requests-with-individual-ha-commits) measured **39.72–42.01 requests/s** across 1, 2 and 4 clients. All six trials recovered the same nine tables after promotion and cold restart with no serialization retries. This is the relevant baseline for work that requires independent durable commits. The prepared rate above excludes that work. A separate shared-client run verified the bytes in all 64 socket and mapping timing pairs.

Cleanup retired 13,593 files in nine groups from previous build and verification runs. The first 13,460 files freed 12,642 MiB after compression, before rebuilding. A final 133 obsolete release outputs occupied 201 MiB and compressed to 70 MiB. The combined net reduction was about 12.5 GiB. The selection included old executable copies, intermediate libraries, Docker probe bundles, VM disks and ramdisks, allocation-meter binaries, regenerated comparison output and disposable replica contents. Source, benchmark inputs, answer files, measurements, prior reports, captures and the upgrade fixture were retained. Each retired group was compared against its compressed archive and verified by SHA-256. The local manifests are under `work/backup/m39ac3b/retired/`. Backups are outside Git.

## What to do next, in order

1. **Profile durable HA publication.** Instrument writer queue time, snapshot building, bytes written per replica, synchronization waits, manifest replacement and acknowledgement. Repeat the 400-write test, compare p99 latency at 1, 2 and 4 clients, and separate storage costs from SQL processing. Evaluate group commit with per-request durability only after measuring those costs. Recheck every kill and power-loss boundary.
2. **Make standalone publication recoverable (I45).** Fence a second writer before reading a directory. Write and sync a candidate on the same filesystem, atomically replace the file and sync the directory. Handle uncertain outcomes explicitly. Inject disk-full, process kill and power loss around each boundary. Verify every old or new snapshot is complete and no acknowledged commit disappears.
3. **Finish the reference integrity work.** Measure validation with high-cardinality parent keys and many children. Reuse a version-checked index for eligible parent lookups. Compare every optimized result against the current equality function for composite keys, NULLs, mixed numeric types, wide integers, repaired transactions and rollback. Audit column changes used by CHECKs and defaults and add a schema migration verifier for older files.
4. **Isolate the prepared SQL gap (I43).** Interleave 4f85067, e69371a and the current binary on identical cores. Time each table group separately and include duplicate binaries as a noise control. Compare generated instructions, cache misses, index builds, allocation sizes, reply formatting, worker launch and barriers against the indexed C implementation. Require exact replies, identical final tables and repeatable improvement on both seeds. Keep compilation outside the execution timer.
5. **Reduce remaining memory traffic.** Measure direct projection into reusable result buffers, compact null flags, stable row spans and gathered writes. Check every span through rollback, buffer reuse, disconnect and acknowledgement timeout. Measure the remaining server-to-mapping copy before changing ownership. Preserve synchronization needed for publication and memory lifetime.
6. **Qualify actual NUMA hardware.** Use at least two physical memory nodes with one Docker member per node. Verify CPU and memory masks and first-touch placement, compare local and remote accesses, then kill the active member under load. Measure acknowledged-commit survival, failover time, memory use and p50/p95/p99 latency through promotion and failback. Test restore on independent storage. A VM result alone cannot qualify physical locality.
7. **Close language and deployment gaps.** Exercise quoted identifiers, window frames, unknown functions, DATE/TIMESTAMP semantics, real indexes and native expression behavior. Add native PL/SQL support for bare calls and quoted locals, then packages, collections, cursor loops, bulk operations and dynamic SQL. Require emitted-code evidence and negative tests for every new path. Set memory budgets for executable code, snapshots, results and indexes. Run long mixed read/write workloads and a larger analytical suite before production sign-off.

## Reproduce the checks

Start in `$HOME/projs/oracle-rust`. Use only a disposable test directory. Run one heavy check at a time. The temporary directory below keeps build scratch inside the project.

```bash
mkdir -p work
export TMPDIR="$PWD/work"
export RUST_TEST_THREADS=1 CARGO_BUILD_JOBS=2
cargo test --locked --test failover local::
cargo test --locked --test snapshots reference
cargo test --release --locked --lib --tests
cargo build --release --locked --lib --bin oracle
bash tests/benchmark/tpcc/check.sh
```

Use the new trace directory printed by the last command for the [Clang, replay and cost procedures](oracle-rust-benchmarks.md#hand-coded-c-reference-for-the-resident-workload). See the [Docker setup and placement rules](README.md#docker-numa-test), [single-member recovery](README.md#single-node-docker-crash-recovery) and [multi-member procedure](README.md#docker-failover-test). Keep verified initial rows, request boundaries, exact reply bytes, per-table outputs and compiler flags alongside every timing run.

## Complete change index

The following index covers repository history from the first scaffold through the restart fix and its review. Dates follow the original commits. Descriptions summarize the subject at that time, including superseded implementations and unsuccessful experiments. Inspect any patch with `git show HASH`. For working observations between commits, follow the [chronological engineering log](history-oracle-rust.md) and the [per-milestone verification register](end-to-end-tests.md).

### 2026-12-22

| Commit | Change |
|---|---|
| `5f4e6a7` | M0 — scaffold oracle-rust — from-scratch server, SQL engine, TTC transport |
| `10a5936` | M1 — server transport and SQL engine, 4 tests green |
| `adb6a3f` | M2 — docs, RE evidence, and hardened auth/storage |
| `62e1f1e` | M3 — sqlparser Oracle dialect + MLIR IR executor, 7 tests green |
| `99c1a35` | Multi-table JOIN select support with tables vec |
| `ae7d0b9` | Remove generated antlr files from tracking |
| `9da3393` | Ignore generated antlr output dir |
| `c234284` | Update milestone plan and history with JOIN + toolchain commits |
| `1963c2c` | Multi-table join execution with join_on condition, 8 tests green |
| `224eb10` | Record join execution in history log |
| `7186b50` | Native backend via clang-24 dlopen with join differential test |
| `9a80ce2` | Document project-relative home directory conventions |
| `8d64de4` | Ignore native pipeline artifacts |
| `b20cd93` | Update M8 plan with native_pipeline verification |

### 2026-12-23

| Commit | Change |
|---|---|
| `bb90cbe` | Add rule 13 — never evaluate $HOME itself, use the resulting path |
| `1637047` | M10 — SQL surface completion — conditions, grouping, set ops, joins, dates |
| `57efbde` | Record M10 in history and plan (1637047) |
| `6bdb352` | M9 RE evidence from zword decompiles (nsd/nss/nsrecv/nsdh chain, ORA-12569 root cause) |
| `90f4949` | Record oracle-zword-output repo location and codebase-memory project |
| `d07ac85` | Gitignore work/graphify clone and graphify-out graphs |
| `35f2810` | Record graphify knowledge graphs for oracle-rust and oracle-zword-output |
| `084c98f` | Add rule 14 — human-readable code (size limits, meaningful names) |

### 2026-12-24

| Commit | Change |
|---|---|
| `ce1a556` | M9 — implement dual TNS checksums and nsgetaddr response body |

### 2026-12-25

| Commit | Change |
|---|---|
| `7097374` | M11a — fix silent-NULL/Empty traps. add CASE, CAST, binds, scalar functions, quoted ids |
| `9641b59` | M11b — subqueries, derived tables, and WITH/CTEs |

### 2026-12-26

| Commit | Change |
|---|---|
| `3e3312e` | M11c — window functions, ROWNUM, FETCH FIRST WITH TIES / OFFSET |
| `ad64421` | M11d — MERGE and INSERT ... SELECT |
| `8fad2a9` | M11e — general ON expressions and multi-column USING |
| `0568318` | M11f — parse and enforce CREATE TABLE constraints |
| `a34f3d1` | M11g — CREATE INDEX multi-column and UNIQUE |
| `39e7ecc` | M11h — DISTINCT aggregates, STDDEV/VARIANCE, NULLS FIRST/LAST, IS DISTINCT FROM, % and \*\* |
| `74d1fe9` | M11i — TRUNCATE, CREATE TABLE AS SELECT, ALTER DROP/MODIFY, DROP IF EXISTS |
| `f438fc2` | M11j — parenthesized compounds, NATURAL JOIN, views, SAVEPOINT |
| `9c7c897` | M11k — quantified ANY/ALL, MEDIAN/LISTAGG, EXTRACT/ADD_MONTHS/MONTHS_BETWEEN/TRANSLATE, INSERT RETURNING |
| `ad6bc10` | M11l — sequences NEXTVAL/CURRVAL, REGEXP_\*, standalone VALUES, N'' literals, GRANT/REVOKE/COMMENT/SET TRANSACTION |
| `8f93fe0` | M12 — PL/SQL anonymous blocks, procedures/functions, cursors, exceptions |
| `9763fa7` | M13 — expression MLIR lowering + interpreter shared by SQL and PL/SQL |
| `b1d0990` | M14 — x86-64 JIT machine-code generation for numeric/boolean expressions |

### 2026-12-27

| Commit | Change |
|---|---|
| `b394377` | M15 — PL/SQL statement MLIR + x86-64 codegen for numeric blocks |
| `0dddcb1` | TPC-H (Q1/Q5/Q6/Q12/Q22) and TPC-C (5 transaction types) harnesses with timing reports |
| `b2691fe` | M16 — PL/SQL CASE statement with MLIR + x86-64 codegen. fix loop end-block fall-through |
| `b2f71e2` | M17a — INSERT ALL/FIRST, UPDATE ... FROM, DELETE ... USING |
| `c9b2667` | M17b — GROUPING SETS, ROLLUP, CUBE, FETCH FIRST PERCENT, SAMPLE |
| `5478965` | M17c — CONNECT BY hierarchy, PIVOT and UNPIVOT |
| `851a691` | M17d — SYNONYM, object TYPE registration, ALTER TABLE RENAME |
| `4214e51` | M17e — NEXT_DAY, LAST_DAY, CONVERT, XMLAGG, CORR, REGR_\* aggregates |
| `455fc84` | M17f — LATERAL/TABLE(), limited MODEL, DATE literal validation, ORA-00900 fallbacks |
| `e3e09c7` | Refresh TPC-H/TPC-C results after M17a-f (all queries ok, TPC-C 600/600) |
| `aac8439` | Replace ooo- prefix with subject- across tracked tree |
| `bc6a05a` | Rename subject-\* to oracle-rust-\* (the actual project subject) |
| `dded94b` | Refresh req/plan, create issues ledger, add CTO handoff |
| `844b762` | Run resident SQL sessions with Linux NUMA placement |
| `04570e8` | Probe resident equality joins with ordered hash buckets |
| `5949d6c` | Avoid whole-table copies and repeated compilation in resident SQL |
| `2f48ffe` | Bound executable memory retained by the SQL and PL/SQL JITs |
| `bb49026` | Verify isolated resident databases with one NUMA node per Docker container |
| `e37a137` | Fence a resident standby and publish durable serializable SQL transactions |
| `c369093` | Exercise NUMA failover and cold recovery with Docker SIGKILL |
| `1100401` | Record published in-memory TPC-C and TPC-H reference results |
| `383fc65` | Execute resident SQL with versioned lookups and streaming scans |
| `b8991cc` | Record paired release timings and resident SQL verification |
| `174f2a3` | Verify cold recovery after killing the only database process |
| `6bd216b` | Compare resident SQL throughput against local controls and published vendor results |
| `ab674a3` | Compile PL/SQL control flow and typed SQL expressions to native code |
| `d96c6ec` | Execute SQL pipelines and staged writes through generated x86-64 code |
| `5e58805` | Share native numeric kernels across query values and preserve math operands |
| `640302c` | Make the resident throughput controls reproducible and report final timings |
| `311f0d3` | Record the final native execution and comparison review |
| `fb388e4` | Export the original TPC-C trace and verify native SQL replay |
| `5bf7712` | Compare native SQL against shared-warehouse pthread workers |
| `734978e` | Fuse filtered resident projection and counting into native loops |
| `d757cdb` | Build the pthread reference with native Clang full LTO and PGO |
| `23f3077` | Run independent SQL programs on scoped native workers with atomic publication |
| `8845612` | Bind resident reads and updates before launching native SQL workers |
| `d400f8c` | Undo displaced rows instead of cloning entire batch tables |
| `bc5a0e5` | Back up a live committed generation and restore into a fresh HA directory |
| `5287c2e` | Parallelize SQL parsing and native batch compilation |
| `e1e7877` | Publish native parallel SQL batches as one durable transaction |
| `ad9150b` | Generate SSE2 filtered counts over resident numeric index groups |
| `9b16057` | Bind ordered resident projections and compile first-row selection |
| `1a7c0f6` | Bound HA sessions, batch threads and idle socket waits |
| `5b71128` | Record the native SQL comparison and admission review |
| `b1e0f0c` | Reuse bound numeric and typed kernels across batch expressions |
| `3d4672a` | Reject invalid literals before publication and preserve UTF-8 SQL text |
| `52b81cd` | Measure resident SQL phase and per-row costs independently |
| `3e3b131` | Format resident SQL replies directly into one output buffer |
| `fe587bf` | Prove unchanged numeric keys distinct before running resident updates |
| `3331fe8` | Record the resident constraint and recovery review |
| `0e7a892` | Share typed assignments and native WHERE kernels across batch sites |
| `cfa388e` | Verify independent warehouse commits through promotion and cold recovery |
| `04d1e27` | Compare hand-coded C only against fully prepared native SQL execution |
| `b138820` | Borrow resident index hits through native scans and mutation staging |
| `d462fcc` | Record the prepared index execution review |
| `047b6c1` | Project only selected rows into native batch replies |
| `836865b` | Overlap bounded replica file synchronization before durable publication |
| `bc64fb4` | Record the grouped publication recovery review |
| `d77c965` | Stage assigned SQL cells and undo mixed updates in reverse order |
| `e030e59` | Exercise failed publication barriers and uncertain commits on a warm standby |
| `f50ab83` | Record publication fault coverage and recovery review |
| `8f8e248` | Use verified integer offsets and compact groups for resident SQL lookups |
| `b2306c9` | Verify durable transactions across abrupt guest power loss |
| `29645b8` | Record guest power recovery review |
| `7370ebd` | Reuse exclusively owned table allocations across indexed writes |
| `22258a7` | Record exclusive write review and rollback evidence |
| `c5415f8` | Build affected-row replies in one owned SQL buffer |
| `da447e6` | Enforce HA reply byte limits before publishing transactions |
| `bd67d3d` | Specialize SQL result writing for unlimited embedded queries |
| `e610032` | Record the prepared projection and HA writer review |
| `4d619e4` | Stop native first-row selection after a proven ordered match |
| `5a77882` | Write integer SQL results from a stack buffer |
| `4d097a7` | Record numeric result verification and post-commit review |
| `edc472a` | Probe dense numeric equality pairs in resident SQL |
| `401cbff` | Prepare signed numeric INSERT literals before native execution |
| `dcd50ad` | Record signed literal verification and graph review |
| `728d127` | Keep wide integer keys exact through native SQL and PL/SQL execution |
| `1e39dee` | Record native integer review and release verification |
| `8eb7775` | Reuse worker reply storage and gather borrowed SQL results on the HA socket |
| `23baaa4` | Record live pooled reply verification and review |
| `646c930` | Borrow complete Unix batch requests and gather CLI writes |
| `b19a866` | Record Unix transport verification and graph review |
| `b1c292d` | Stream unordered native SELECT hits directly into projected results |
| `c3e01ba` | Record fused scan verification and post-commit review |
| `3b699f8` | Measure reusable and immutable shared reply handoff between local processes |
| `4110426` | Offer bounded per-session Linux shared memory for large local SQL replies |
| `95ac950` | Record shared reply verification and descriptor lifetime review |
| `257a9c2` | Reduce worker-local warehouse payment totals at the existing C phase barrier |
| `ccd5aa2` | Record payment reduction verification and phase review |
| `0fc54f4` | Reuse SQL index version tokens and release finished table groups |
| `8c96c70` | Record index lifetime and snapshot verification |
| `20c2ace` | Prefetch checked primary cells while building resident two-key indexes |
| `c44a58c` | Record the two-key lookahead review and recovery evidence |
| `246af59` | Share bound numeric kernels and store common SQL operands inline |
| `819f200` | Record the shared kernel verification and review |
| `4f76f99` | Inline checked numeric evaluation in prepared SQL callers |
| `90cbe6c` | Record native call and shared client recovery verification |
| `2198133` | Admit autocommit writers before selecting durable snapshots |
| `87efc0b` | Record writer admission review and crash evidence |
| `773be03` | Publish bounded row suffixes for append-only changes to large tables |
| `7d4c3ed` | Record append publication and recovery review |
| `8742651` | Reuse synchronized replica names within a writer lifetime |
| `f221f40` | Record directory sync review and six-boot evidence |
| `ae166a2` | Use resident paired-key probes on small tables |
| `342841a` | Record paired probe review and live rollback evidence |
| `10d1975` | Open a real transaction for standalone BEGIN commands |
| `921feab` | Record transaction entry review and cold-restart evidence |
| `e785bf1` | Reuse verified ordering within versioned resident index groups |
| `87afd94` | Record ordered group review and live rollback evidence |
| `f2c27d8` | Stream single SELECT results through the native batch reply writer |
| `364a94a` | Record single-query projection review and recovery evidence |
| `71e22a2` | Bind resident write constraints once per destination table |
| `6ed5c56` | Record write constraint review and rollback evidence |
| `fdad8f6` | Validate and bind MERGE destinations before reading source rows |
| `2389410` | Record MERGE review and process recovery checks |
| `912c62f` | Preserve quoted read columns and bind SELECT owners after FROM |
| `6b7e080` | Record quoted column binding review and shared reply evidence |
| `d1a72a2` | Stage prepared updates directly in partition undo journals |
| `dd729c9` | Record partition journal review and recovery evidence |
| `388545e` | Isolate derived SQL relations from the transaction catalog |
| `73b3185` | Record derived relation scope and restart review |
| `84f44f4` | Reject unknown write destinations before SQL execution |
| `203a6ce` | Record named write binding and recovery review |
| `fb0329b` | Verify shared client receive bytes on the durable warehouse workload |
| `a99d35b` | Record shared delivery review and reversed durable controls |
| `360d349` | Store prepared UPDATE assignments in one buffer per worker |
| `53fc318` | Record the worker storage execution review |
| `27421dc` | Record the prepared assignment lifetime comparison |

### 2026-12-28

| Commit | Change |
|---|---|
| `74fc78a` | Reuse local scalar storage after native code publication |
| `8602a39` | Record the compact expression publication review |
| `7afc6b7` | Record the rejected binding dispatch experiment |
| `2bb9a40` | Index consecutive equality pairs as row ranges |
| `6e514e0` | Record the consecutive pair index review |
| `4afd55f` | Bind numeric JIT input kinds before scanning rows |
| `e4abee4` | Record the numeric input binding review |
| `20119a6` | Overlap private marker sync with the final replica group |
| `13d397a` | Record the grouped publication review |
| `05e0490` | Expose scoped in-place replies to trusted Rust clients |
| `98160f6` | Record the scoped shared client review |
| `c274313` | Process each mutation candidate in one generated call |
| `8cd1d61` | Record the native mutation loop review |
| `0bba6b3` | Scope prepared write indexes to one worker table group |
| `87da28a` | Record the scoped index lifetime review |
| `917efd4` | Reuse gathered primary keys when the second coordinate is constant |
| `689621d` | Record the gathered key construction review |
| `f26bc5c` | Reuse validated coordinates while building two-column indexes |
| `cab47a5` | Record the grid construction review |
| `08b8e8f` | Bind ORDER BY source columns independently of the visible SQL result |
| `a406145` | Record the ordering review and catalog upgrade regression |
| `2a8f20f` | List all 19 warehouse SQL shapes with examples and frequencies |
| `f7352eb` | Preserve durable compound query layouts across upgrades |
| `a5dc1d1` | Record the durable compound query review |
| `75d8f00` | Accept standard PL/SQL cursor declarations in native blocks and procedures |
| `9650a8c` | Record the native cursor declaration and recovery review |
| `27841ef` | Borrow prepared read plans through native projection and drop them in place |
| `8bcea6c` | Record the native read ownership and recovery review |
| `74ace02` | Count repeated stock thresholds in one timed pass in the indexed C benchmark |
| `1e849ef` | Record the indexed C stock count review |
| `55973cf` | Generate native prefix lookups for counts over compact integer groups |
| `5b33be3` | Record the native range-count review and recovery evidence |
| `0f2b598` | Emit NULL guards before comparisons in native conjunctions |
| `49d5445` | Record the pending-order predicate review |
| `674e9a9` | Execute prepared UPDATE predicates in place in native batch workers |
| `d3b7734` | Record the native UPDATE ownership and undo review |
| `4f85067` | Avoid full-row staging for keyed updates with no competing row |
| `5e0d6f0` | Record cardinality and undo review for keyed updates |
| `e69371a` | Reject orphaned child rows before local SQL publication |
| `1047074` | Record the standalone publication and HA reference review |
| `4a626ba` | Preserve standalone SQL constraints and bind references before publication |
| `2ae6557` | Record the restart and reference validation review |
