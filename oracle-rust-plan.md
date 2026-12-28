# oracle-rust-plan.md — Oracle DBMS Server Rust Clone Milestone Plan

Status as of 2026-12-27 (HEAD `bc6a05a`). Every milestone below is committed
and green (`cargo test --release --lib`: 56/56). Open defects are tracked in
`oracle-rust-issues.md`; mental-trace reviews in `oracle-rust-review.md`.

## Scope

From-scratch Rust reimplementation of an Oracle Database server (23ai-compatible
API surface), derived from binary analysis of the reference binary
(`work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree/bin/oracle`, 522 MB,
symbol-rich setuid ELF), REA, and live runs of the reference tools (`sqlplus`,
`tnslsnr`). **Compatibility target (2026-12-28 goal change):** SQL and
PL/SQL language compatibility only — wire/protocol compatibility with
`sqlplus` is dropped; the M9 protocol evidence is retained for the local
transport only.

## Milestones

| # | Milestone | Deliverable | Verification | Commit |
|---|-----------|-------------|--------------|--------|
| M0 | Scaffold | `Cargo.toml`, `src/main.rs`, `.gitignore`, `AGENTS.md`, `oracle-rust-req.md`, `oracle-rust-plan.md`, data home | `cargo build --release`; `oracle --help`; 3 tests green | `5f4e6a7` |
| M1 | Server + SQL engine | TCP listener 1521, TTC packet layer, auth handshake, query exchange, file store + journal | 4 unit tests green; raw TTC client round-trip verified | `10a5936` |
| M2 | Auth + protocol | Username/password validation, bad-credential errors, credential table | error path covered by tests | `adb6a3f` |
| M3 | Storage + transactions | Persistent data files, journaling, COMMIT/ROLLBACK semantics | restart-persistence + rollback tests green | `62e1f1e` |
| M4 | Docs + RE | Design docs, RE evidence, generated ANTLR grammar compiles cleanly | `cargo test --release` 7/7 green | `62e1f1e` |
| M5 | MLIR-style IR executor | `src/mlir.rs` Scan/Filter/Project/Sort/Limit ops over store rows | exercised by dual_select/crud tests | `62e1f1e` |
| M6 | Open-source parser interop | `sqlparser` `OracleDialect` as the SQL parser (test-only use retained) | `OracleDialect` unit tests | `62e1f1e` |
| M7 | Multi-table JOIN | `FROM a JOIN b ON` support | new tests green; all prior tests pass | `99c1a35` |
| M8 | LLVM/MLIR toolchain | clang+mlir built from source (`work/llvm-project`); native pipeline via dlopen | `llvm-config --version` -> 24.0.0; `mlir-opt` present | — |
| M9 | Protocol parity (closed by scope, 2026-12-28) | TNS checksums (`nsck16`) + `nsgetaddr` ACCEPT body; client-first, no greeting | both checksums solved; `sqlplus` interop dropped by goal change — issue I1 withdrawn | `ce1a556` |
| M10 | SQL surface completion | LIKE/ESCAPE, IN, BETWEEN, IS [NOT] NULL, GROUP BY/HAVING, aggregates, set ops, DATE/TIMESTAMP literals, FOR UPDATE (parse) | new surface tests green; all prior tests green | `1637047` |
| M11a | Correctness traps + core functions | CASE/DECODE/CAST/binds/quoted ids; silent-NULL/Empty traps fixed | tests green | `7097374` |
| M11b | Subqueries, derived tables, CTEs | scalar/`IN`/`EXISTS` subqueries, FROM-subqueries, `WITH` | tests green | `9641b59` |
| M11c | Window functions, ROWNUM, FETCH FIRST | window functions, ROWNUM, `WITH TIES` / OFFSET | tests green | `3e3312e` |
| M11d | MERGE, INSERT ... SELECT | MERGE (UPDATE/DELETE/INSERT arms), INSERT ... SELECT | tests green | `ad64421` |
| M11e | General ON, multi-column USING | arbitrary boolean ON expressions, multi-column USING | tests green | `8fad2a9` |
| M11f | CREATE TABLE constraints | parse and enforce constraints on DML | tests green | `0568318` |
| M11g | CREATE INDEX | multi-column and UNIQUE indexes (metadata only) | tests green | `a34f3d1` |
| M11h | Aggregates, NULL ordering | DISTINCT aggregates, STDDEV/VARIANCE, NULLS FIRST/LAST, IS DISTINCT FROM, `%` / `**` | tests green | `39e7ecc` |
| M11i | DDL completion | TRUNCATE, CREATE TABLE AS SELECT, ALTER DROP/MODIFY, DROP IF EXISTS | tests green | `74d1fe9` |
| M11j | Compounds, views, SAVEPOINT | parenthesized compounds, NATURAL JOIN, views, SAVEPOINT | tests green | `f438fc2` |
| M11k | Quantified comparisons, functions | ANY/ALL, MEDIAN/LISTAGG, EXTRACT/ADD_MONTHS/MONTHS_BETWEEN/TRANSLATE, INSERT ... RETURNING | tests green | `9c7c897` |
| M11l | Sequences, REGEXP, no-ops | NEXTVAL/CURRVAL, REGEXP_*, standalone VALUES, N'' literals, GRANT/REVOKE/COMMENT/SET TRANSACTION | tests green | `ad6bc10` |
| M12 | PL/SQL interpreter | anonymous blocks, procedures/functions, cursors, exceptions | tests green | `8f93fe0` |
| M13 | Expression MLIR | shared SQL + PL/SQL expression lowering + interpreter | 35/35 green | `9763fa7` |
| M14 | x86-64 JIT | native machine code for numeric/boolean expressions | 36/36 green | `b1d0990` |
| M15 | PL/SQL statement codegen | PL/SQL MIR + x86-64 emission for numeric blocks, interpreter fallback | 41/41 green | `b394377` |
| Bench | TPC-H / TPC-C harnesses | Q1/Q5/Q6/Q12/Q22 and 5 TPC-C transaction types with timing reports | all queries ok; TPC-C 600/600 | `0dddcb1` |
| M16 | PL/SQL CASE + codegen | searched/simple CASE, MLIR + x86-64; loop end-block fall-through fix | 47/47 green | `b2691fe` |
| M17a | Multi-table DML | INSERT ALL/FIRST, UPDATE ... FROM, DELETE ... USING | tests green | `b2f71e2` |
| M17b | Grouping constructs | GROUPING SETS / ROLLUP / CUBE, FETCH FIRST PERCENT, SAMPLE | tests green | `c9b2667` |
| M17c | Hierarchical / pivot | CONNECT BY (PRIOR, START WITH, NOCYCLE, LEVEL), PIVOT / UNPIVOT | tests green | `5478965` |
| M17d | DDL objects | CREATE/DROP SYNONYM, CREATE/DROP TYPE, ALTER TABLE RENAME [COLUMN] | tests green | `851a691` |
| M17e | Date + aggregate functions | NEXT_DAY, LAST_DAY, CONVERT, XMLAGG, CORR, REGR_* | tests green | `4214e51` |
| M17f | Derived tables, MODEL, errors | LATERAL / TABLE(), limited MODEL, DATE literal validation, ORA-00900 fallbacks | 56/56 green | `455fc84` |
| Bench refresh | Benchmarks after M17 | re-measured TPC-H / TPC-C after M17a–f | TPC-H all ok (sum of medians ≈ 2163 ms); TPC-C 600/600 (7.91 txn/s) | `e3e09c7` |
| Docs | Naming correction | `ooo-*` → `subject-*` → `oracle-rust-*` (actual subject); rule 10 pinned | comment/doc-only | `aac8439`, `bc6a05a` |

## Inter-milestone dependencies

- M11a–l build on the M10 parser/executor; M12 PL/SQL builds on the M10
  expression evaluator; M13 unifies SQL and PL/SQL expression evaluation
  behind one MLIR lowering, M14/M15/M16 add machine-code generation on top.
- M17a–f are gap-driven: every item was verified missing against
  `oracle-rust-sql-gaps.md` before implementation.
- Benchmarks run on the M17f engine; numbers in `work/tpch/results.md` and
  `work/tpcc/results.md` are dated to engine commit `4214e51` / refreshed
  in `e3e09c7`.

## Design decisions recorded

1. Start from the **free 23ai RPM** (downloaded, sha256 in `oracle-rust-req.md`)
   because it is the supported no-license Linux server binary; the Rust
   build targets the same SQL/PL/SQL surface, not the
   proprietary internals.
2. `oracle` binary name and `sqlplus`/`tnslsnr` sibling layout are preserved
   as observed; the Rust build emits `oracle` (server) for local
   SQL/PL/SQL clients.
3. Parser, executor, and storage are written from scratch in Rust (no
   `sqlparser` in the execution path, no SQLite) so the clone is genuinely
   rebuilt, not a wrapper.
4. REA evidence goes to `work/rea-evidence/`; symbol/disassembly facts to
   `work/notes/`; both recorded in `oracle-rust-exp.md`.
5. SQL and PL/SQL share one expression MLIR; native code generation is
   best-effort with exact interpreter fallback — a block that cannot be
   compiled still runs correctly.
6. Benchmarks are teaching-clone harnesses with documented adaptations
   (nested-loop joins, ISO-text dates, no PK/FK on fact tables), not
   canonical TPC runs. Quote results only with those caveats.

## Risks / open questions

1. **Compatibility risk is now language-level, not wire-level.**
   `sqlplus` interop is out of scope (goal change 2026-12-28, issue I1
   withdrawn). Remaining compatibility risk: SQL/PL/SQL surface gaps
   (issues I4, I5, I7, I8; audits in `oracle-rust-sql-gaps.md` /
   `oracle-rust-plsql-gaps.md`).
2. **Join performance**: nested-loop joins dominate TPC-H Q5 (≈1.9 s of the
   2.16 s total). Hash/merge join strategies are the main performance lever.
3. **No concurrency**: single-user engine; `FOR UPDATE` is a parsed no-op,
   commits happen per statement. Multi-user use needs a locking design.
4. **Dates are ISO text**, not a date value type (issue I4); **indexes are
   metadata only** and table-level constraints are not persisted (issue I5).
5. The reference server cannot be run in this environment (no `oracle` OS
   user / root), so ground truth comes from extracted binaries, strings,
   and packet captures.

## Next milestones (proposed, not committed)

| # | Milestone | Target | Blocking issues |
|---|-----------|--------|-----------------|
| M18 | sqlplus interop — **DROPPED 2026-12-28** | goal change: SQL/PL/SQL compatibility only; no wire interop work | — |
| M19 | Real DATE/TIMESTAMP type | date value type, arithmetic, `TO_DATE`/`TO_CHAR` formats | I4 |
| M20 | Indexes + constraint persistence | B-tree/hash indexes, persist table-level constraints | I5 |
| M21 | PL/SQL depth | packages, records/collections, dynamic SQL, parameterized cursors | I7 |
| M22 | Concurrency | locking, real `FOR UPDATE`, transaction isolation | — |
| M23 | Join strategies + re-benchmark | hash/merge joins; re-run TPC-H/TPC-C at larger scale | — |

## Resident database priority — Gap Registry, 2026-12-27

| Milestone | Component | Supply | Design and gate |
|---|---|---|---|
| M24 storage and entry | COMPOSITION | HAVE | Default RAM Store, explicit -d compatibility, typed Arc table snapshots on explicit begin/savepoint only, local --sql via run_sql_with. Verify no file I/O, restart, errors, rollback, full suite. |
| M24 NUMA | NEW | HAVE | Linux auto interleave eligible memory nodes, off, explicit interleave and node:N with CPU intersection. Apply before load and benchmark generation. Verify syscall behavior, restricted affinity and two-node guest. |
| M25 DML | EXISTS | HAVE | After M24, validate borrowed existing and staged rows, avoid copying complete tables for sparse updates. Check failed statements and returning rows. |
| M25 SELECT | COMPOSITION | HAVE | After M24, filter borrowed scans, move intermediate data, probe ordered hash buckets on USING/NATURAL with SQL NULL semantics and retain ON fallback. Compare full results and run both adapted harnesses. |

Gate each milestone on isolated bounded tests, interactive CLI and post-commit code review. Previous proposed M18–M22 remain separate. M25 takes up the equality join portion of M23.

### M25 execution order
- M25a: validate join key interpretation against parser output. Use ordered right-hand buckets keyed by common non-null values. Preserve general-expression evaluation and outer-join order. Represent already computed inputs with Seed, even when empty.
- M25b: use borrowed existing and staged row iterators, stage only UPDATE matches, filter directly on the resident source, reuse compiled predicates per scan and measure full workload equivalence. Reuse the existing codegen.rs frame and mlir/expr.rs fallback.

### M26 — SQL expression cache, after M25b

| Milestone | Component | Supply | Design and gate |
|---|---|---|---|
| M26 | EXISTS | HAVE | Bound SQL JIT executable memory. Keep mappings alive while prepared scans hold a reference, release them on eviction. Check distinct-predicate growth in /proc, eviction during active evaluation, release tests and both benchmarks. |

M26 refinement: the identical lifetime defect reproduced independently for PL/SQL. Consolidate both mmap paths in one shared cache implementation with separate SQL and PL/SQL instances to preserve the two calling conventions. Use FIFO eviction at 4 MiB of cached executable pages per instance (1,024 ordinary 4 KiB mappings), temporary ownership for oversized entries, and Arc handles for running code. Verify both workloads.

### M27 — Docker verification
| Milestone | Component | Supply | Design and gate |
|---|---|---|---|
| M27 | COMPOSITION | HAVE | One Docker container per distinct allowed node with local CPUs and exactly one allowed memory node. Verify actual masks, live SQL, private page placement, disjoint stores and invalid node rejection. Test physical node 0 and two virtual nodes. No host configuration change. |

### M28–29 — resident primary and standby on one Linux host
| Milestone | Component | Supply | Design and gate |
|---|---|---|---|
| M28 | COMPOSITION | HAVE | Reuse typed Db and Arc sharing, SQL execution and savepoints. One Unix socket under a shared local directory, one kernel writer lock, separate member locks. Private serializable snapshots, optimistic generation check, discard on error or disconnect. Sync both copies of changed tables and catalog before atomic CURRENT replacement and directory sync. Standby refreshes in RAM and reconciles under the writer lock on takeover. Exercise conflict, integrity, kill, rejoin, cold recovery and damage. |
| M29 | COMPOSITION | HAVE | Reuse Docker placement probe with distinct nodes. Kill real active container during an open transaction, check automatic promotion, restart, second kill and cold recovery. Verify SQL on each transition. |

### M30 — resident execution, after M29
| Component | Supply | Design and gate |
|---|---|---|
| EXISTS | HAVE | Stop recomputing numeric equality scans in SELECT and UPDATE. Cache narrow row-position indexes per Store with table-version checks, maintain positions across appends and non-key changes. Always retain the full predicate check. |
| COMPOSITION | HAVE | Prepare expressions once, compact large constant IN sets and reuse evaluator scratch. Fuse resident scan with projection and simple aggregates. Keep the materializing path for complex and order-sensitive expressions. |
| COMPOSITION | HAVE | Reduce row copying in inner equality joins. Preserve duplicate order, fallback, NULL and ROWNUM semantics. |
| EXISTS | HAVE | Compare frozen and rebuilt binaries on the same CPU in alternating order. Check every TPC-H result and every final TPC-C table, the release suite, Linux policy, Docker isolation and kill recovery. |

M30 refinement from profile and code review. A text BETWEEN scan requested 4209260 bytes for 512 rows after the first pass. Borrow literal and row operands for simple non-native WHERE conjunctions. Only push filters through inner USING chains where sampling and row positions are irrelevant, and keep the full residual. The HA service creates a Store per transaction. Carry weak versioned lookup state between transactions of one client to avoid rebuilding the same access path on every autocommit.

### M31 — single-member recovery
| Component | Supply | Design and gate |
|---|---|---|
| COMPOSITION | HAVE | Exercise member 0 alone with the existing one-node Docker CPU and memory controls, local disk mount, SQL socket and SIGKILL. Verify committed state, private insert/update/delete and rollback, process death, exact recovery and continued writes after cold startup. Keep the two-node test. |

### M32 and M33
| Component | Supply | Design and gate |
|---|---|---|
| COMPOSITION | PARTIAL | M32. Pair primary vendor disclosures with executable local controls. Repeat the same seeded drivers pinned to one CPU with an in-memory SQLite adapter. Check final table contents and query results before reporting rates. |
| NEW | GAP | M33. Preserve numeric codegen. Compile all other PL/SQL statements and expressions into x86-64 call sites and branch edges using the existing W^X publisher. Test native execution after return, exceptions, lazy evaluation, SQL and stored calls. See plsql-plan.md. |
- M32 COMPOSITION / HAVE. Verified both local controls. No identical-scale commercial installation is available.
- M33 NEW / GAP. Share one typed scalar emitter for procedural and SQL contexts. Lower expression operands at compile time. Compile CASE, membership and short circuit branches. Keep SQL group state as runtime data. Remove recursive grouped evaluation and the flat instruction interpreter.
- M34 NEW / GAP. Generate the relational operator call chain, statement execution and borrowed predicates. Preserve resident scan fusion. Check the live CLI with tracing, release suites, recovery, differential outputs and remeasure.
- M33 NEW / HAVE. Joint debug gate passed for 95 tests. The SQL statement and pipeline test remains red for M34. Oracle syntax gaps remain in I7.
- M34 NEW / HAVE. Generated SQL dispatch, execution plans, compound sets, mutations, predicates and computed input binding. Debug and release suites passed, including the unchanged retention tests.
- M35 EXISTS / PARTIAL. Changing numeric literals retained a separate code page for each bind value. Parameterize native frame values and test code sharing, mixed values, eviction and safe math call frames. Check original result sets, performance and Docker recovery again.
- M36 COMPOSITION / PARTIAL. Retain the same-host SQLite comparison as an optional reproducible test. Use the existing SQL workload generators unchanged. Validate row counts, result contents, expected fixture count and command success. Keep SQLite outside the product dependency graph.
- M35 EXISTS / HAVE. 101 default release tests and the explicit Linux policy test passed. The optimized comparison produced 11207.66 operations/s and 7.859 ms. A separate differential matched all 14 outputs.
- M36 COMPOSITION / HAVE. Standalone control test and five rounds passed. Each compared 14 default and nine indexed outputs. The external products were not installed. See oracle-rust-benchmarks.md for primary disclosures, units and reproduction.

### C reference and production readiness — Gap Registry
| Milestone | Component | Supply | Acceptance |
|---|---|---|---|
| M37 | COMPOSITION | HAVE | Export original nine tables, typed requests, SQL stream, every SELECT and final tables from the existing seeded harness. Verify replay. The C cross-check follows in M38. |
| M38 | NEW | HAVE | C scan and indexed implementations of five operations, one shared warehouse, deterministic transaction dependencies, one and multiple threads, bounded runner and sanitizer checks. Measure original SQL and pre-parsed native execution on the exact same trace. |
| M39 | EXISTS | PARTIAL | Profile the largest gaps and apply reference techniques to general SQL. Test-first for semantics and resource use. Recheck the workload, recovery, concurrency and analytical outputs. |
| M40+ | EXISTS | PARTIAL | Production hardening. Audit startup, parser and JIT limits, transaction isolation, atomicity, durability under faults, backup/restore, monitoring, operator controls, access control, concurrency and wire compatibility. Exercise failover and cold recovery. Keep I1–I9 and PL/SQL coverage open until verified. |

M38 design. Build fixed-size fixture tables from the exported row stream, with checked key layout. Use the input sequence as the dependency order for each shared stock key and district. Keep per-worker writes to disjoint append positions and serialize warehouse increments. Compare scan lookup to dense primary-key slots and maintained order indexes. Include all query results in the timed work and serialize them afterward. Measure scheduling and index setup separately. Use barriers at phase boundaries.

M39a. The M35 allocation trace records 224 allocations per warm stock SELECT and 119 per item SELECT. Reuse the native emitter, prepared predicates, candidate lookup, SQL slots and formatting. Lower plain single-table numeric-filter column projections and filtered COUNT(*) to a bounded native loop by output width. Bind the current schema on each call. Avoid cloning whole schemas or constructing intermediate operators. Leave other shapes on their existing native pipeline. Verify machine traces, NULL and mixed values, aliases and independent bindings, freeze reads and final contents against M37. Remeasure and compare allocations.

M39b. Replace GCC measurement with LLVM Clang at -O3, native architecture and tuning, full LTO and instrumentation-driven PGO. Record compiler, link command and profile provenance. Exercise scan and indexed paths in training and verify every run. Build the sanitizer control separately. Compare both SQL revisions against the same optimized executable.

M39c. Compile a batch of independent table-local SQL statements. Prove at bind time that statement expressions are local and free of session side effects. Keep per-table program order. Reject cross-table constraints and nonlocal statements before starting. Partition one resident snapshot across bounded scoped workers and publish all modified tables together only after successful execution. Reassemble results in SQL order. Measure preparation separately from execution with 1/2/4 workers. Keep the single-statement JIT available for the full supported SQL surface. Compare to the frozen Clang reference.

M39d. The measured workers still entered the numeric compiler for every SELECT and UPDATE. Bind direct query sites and mutation operands at batch compile time with the existing direct and mutation implementations. Emit specialized calls that consume the prepared bindings exactly once. Retain ordinary statement generation for every other eligible operation. Measure preparation and full execution again.

M39e. Profile per-table execution, preparation and publication in the measured parallel SQL mode. Check load imbalance, temporary allocations, compiler locks and index reuse. Choose changes from measured bottlenecks and recheck all reads and final state.

M39e refinement. Use the caller's exclusive borrow to move each table handle into its scoped worker. A drop guard restores table handles on all exits. Keep the original row count and displaced rows per table during a batch. Reverse the changes and truncate appended rows on failure. Preserve copy-on-write behavior for real external snapshots. The batch whitelist allows only append, replace and read operations.

M40a. Use the existing HA storage format as an online, independently restorable snapshot. Validate the source while holding a shared publication lock. Release it before publishing a fresh private directory with two copies and sync the parent. Use Linux RENAME_NOREPLACE to prevent concurrent overwrites. Never initialize the source or replace any existing destination. Verify view, sequence and constraints, exclusion of uncommitted changes, degraded replica recovery, corruption rejection and subsequent SIGKILL recovery.

M39f. Parallelize lexing and parsing of independent statement text. Compile disjoint queues in parallel and use a common bounded scoped worker harness for all stages. Keep the caller thread productive. Verify deterministic input order, bad input and worker errors, compare preparation plus execution with the same metrics, retain a sequential control.

M40b. Opt-in --connect DIR --batch-workers N. Use an explicitly sized request with the existing 16 MiB bound and one SQL statement per line. The response retains the current length framing. Reuse Batch::prepare, scoped execution, existing HA conflict checks and durable publication. No worker commits separately. Read-only batches must not advance the generation. Verify closed and open transaction boundaries and full workload recovery.

M39g. The handwritten stock-level loop scans quantities without per-row operator calls. The frozen trace repeats 100 low-stock counts on 1,000 rows. Bind numeric equality and range operands once and emit a packed x86-64 comparison and count loop for dense probes. Reuse version tokens from resident indexes and the W^X code publisher. Preserve selective probes and typed scalar execution for mixed data. Test odd and even lengths, thresholds, table version changes and mixed values. Compare whole SQL replay with the previous and Clang executables.

M39h. The C reference uses latest-order and pending-order lookups. On SQL, 251 ordered reads still open the general pipeline. Reuse resolve_order and the existing stable sort comparator for projected filtered rows. Generate a final ordered stage in the resident loop. For simple comparable top-one inputs retain the first best row. Continue using the full pipeline for ties, percentage, offsets, expressions and aggregate ordering. Verify aliases, NULL placement, invalid keys, stable ties and all replies. Repeat paired measurements.

M40c. Bound active local sessions and additional worker threads with two
process-wide counters. Reject excess connections without spawning a
thread. Reserve N−1 additional threads before parsing a batch of width N
because the caller handles one lane. A failed reservation follows existing
SQL transaction error handling. Drop reservations on all return and unwind
paths. Apply finite socket read and write inactivity timeouts, with rollback
on disconnect. Read configuration before acquiring writer state. Exercise
overload, invalid configuration, idle rollback, reuse and Docker recovery.

| Follow-up | Component | Generation | Remaining acceptance check |
|---|---|---|---|
| M39i | EXISTS | HAVE | Reduce the measured 19.31 ms of SQL preparation on four workers. Reuse compatible bound plans while preserving parameter isolation and schema changes. Verify all outputs on the original and a second trace. |
| M40d | EXISTS | GAP | Bound per-session query resources and cancellation. Prove no partial transaction on memory pressure, timeout or cancellation. See I10. |
| M40e | COMPOSITION | HAVE | Measure independent replicated commits under concurrent clients, with a latency distribution and a recovery oracle for acknowledged effects. |

M39i. Bind repeated numeric SQL expressions once per batch table using a
bounded cache. Use exact prefix shapes containing operand order, operator,
column name and literal type. Bind schema slots once, share code and a
parameterized typed program, and provide per-site numeric frames, typed
arguments and scratch space. No bindings survive schema changes. Preserve
ordinary preparation for unsupported or oversized expressions. Verify
different operators, tree shapes, argument types, typed NULL and nonfinite
exits, concurrent tables and reordered schemas. Compare paired 1/2/4 worker
runs against the Clang control and a second independently seeded warehouse.

M39j. Scan literals without copying numeric substrings. Validate the entire
number and reject overflow, nonzero underflow and malformed exponents.
Keep PL/SQL range syntax distinct from decimal points. Share UTF-8 quoted
string scanning across national literals and quoted identifiers. Preserve
doubled delimiters and reject unterminated tokens before any statement
executes, including an earlier write in the same batch. Check exact storage
and transaction generation after a kill. Repeat throughput, paired driver
checks and failover with the hardened parser.

M39k. EXISTS / PARTIAL. Reuse the verified replay for phase measurements and
the actual resident SQL interfaces for controlled scans. Measure separately
with an allocation counter, strace and uninstrumented inner loops. Record
process CPU, faults, wall time and worker counts. Compare zero, one and
all matches, numeric and string projections, formatting alone, key validation
and wide mutations at increasing cardinalities. Keep the normal replay free
of instrumentation. Verify the fixture, read stream, final database and
meter arithmetic. Attribute repeated allocations to callers before changing
the engine. GAP remains for removing the measured costs.
M39k EXISTS / HAVE for phase and scaling measurements. M39l GAP for direct
formatting, M39m GAP for unchanged key validation, M39n GAP for repeated
assignment and filter compilation. Avoid extending a microbenchmark result
to the full driver without paired timings.

M39l. Reuse Value display for direct output to the result string. Cache
neither row values nor borrowed SQL beyond the call. Keep 15 decimal
places and the existing std formatter for fractional, nonfinite, negative
zero and very large inputs. Use integer printing for exact small whole
floats. Bound the initial reservation and test empty, irregular, Unicode
and numeric cases against the earlier format. Check flat allocations,
all replies and durable outputs, then alternate old, new and C on both
seeds. Reject any change to emitted bytes.

M39l EXISTS / HAVE. Exact fixed-precision output, one-buffer control,
recovery and paired timing checks passed. Four-worker throughput gains
remain inconclusive. M39m and M39n remain open.

M39m. Reuse Store::lookup_index for an unchanged, single numeric UNIQUE
or primary key. Exactly one numeric bucket per resident row proves there
are no missing, NULL or duplicate keys. Rounded collisions can only refuse
the proof. Snapshot invalidation uses the existing weak version handles.
Keep ordinary validation for assigned keys, composite keys, small tables,
missing or mixed values and duplicate data. Bind update key lists once
per statement. Keep CHECK, NOT NULL and FK active. Verify the exact count
of validation work and allocation scaling, stale version rejection, the
same workload, commit recovery and CLI errors.

M39m EXISTS / HAVE for unassigned singleton numeric keys proven distinct.
GAP for other key shapes, validation of changed keys and cold index costs.
M39n remains open for 200 typed assignment publications during execution
and 100 ordered filter publications at bind time. M40d and M40e remain open.

M39n. The C delivery method binds each request's date and district as
data. Reuse native SQL code for typed literal assignments and ordered
WHERE conjunctions within each table's batch. Use the existing scalar
template key, parameterized typed IR and native filter emitter. Cache
filter code by exact resolved column slots, comparison operators, flags,
argument positions and arity. Keep actual values in private invocation
storage. Bound retained shapes and widths, restore normal compilation
on a miss outside the bounds and discard the lookup table after binding.
Check NULLs, text, dates, varying predicates, different schemas, partial
filters, bound code lifetime, cold recovery and measured code publications.

M39n EXISTS / HAVE. Typed assignments and ordered native filters reuse
compiled code on both workloads. M39o EXISTS / GAP for the now dominant
parsing cost, 195,283 allocations and 15,655 growths at four workers.
Investigate worker heap contention with the same paired oracle.

M40e. Capture request boundaries from the existing driver, including
variable OrderStatus reads. Do not change SQL, tables or request order
within a dependency chain. Run one native batch per transaction using
the process-test harness, a warm standby, the same five phases and the
Clang driver's stock and district scheduling. Check each complete reply
against a verified serial run. Report service latency through retries
of explicit serialization conflicts only, plus wall time including queue
dependencies. Check all 400 independent commits and 200 read requests.
Kill the writer with another open write, verify promotion and cold restart.
Compare all nine tables, allowing only independent append order and the
existing cent precision for the shared warehouse total. Reject corrupted
or incomplete evidence. Measure both seeds at one, two and four clients.

M40e EXISTS / HAVE. Both seeds passed with three client counts, a live
standby, two kills and cold recovery. M40f EXISTS / GAP. Investigate
bounded concurrent or batched file synchronization before publishing a
generation. Preserve both durable copies and test every failure boundary.

M39p. The previous timer excluded Batch::prepare but still admitted
generic dispatch and lazy generation. Use the same driver, table queues,
native scalar ABIs and mutation loop. Add a strict prepared entry point.
Bind literal insert rows with the existing SQL row builder and precompute
equality probe descriptors. Prepare both numeric and typed exits and both
packed tails without running any request. Keep row lookup, validation,
rollback and response construction in execution. Reject incomplete plans
before starting comparisons. Measure worker launch through join on both
sides and retain C's inner loop timer as a separate diagnostic. Require
zero executable publications inside execute and exact replies and final
tables on both seeds. Text and parsed paths remain correctness controls.

M39p EXISTS / HAVE. All 4,851 and 4,852 sites prebound, zero late
publication in the one- and four-worker traces. Both seeds passed the
prepared-only comparison. The batch object currently consumes its
parameters on execution. M39q EXISTS / GAP. Borrow candidate positions
where the version remains immutable to avoid per-statement cloning.
Measure against the strict prepared baseline at all worker counts.
M39r EXISTS / GAP. Evaluate reusable bindings for repeated execution
with different input values and schema invalidation.

M39q design. Follow the direct pointer access in reference.c without
assuming dense or unique keys. Keep existing version checks, scan order
and residual evaluation. Borrow the matching slice from Lookups. Separate
the immutable database reference used by validation from mutable indexes.
Perform any uniqueness proofs before borrowing positions, then end the
borrow before updating indexes or appending. Test pointer identity, empty
and duplicate keys, stale versions, key-changing updates, checks, rollback
and mixed columns. Compare prepared replay with the frozen M39p binary
and verify that the removed allocator site disappears.

M39q EXISTS / HAVE. Borrowed probe slices removed all 3,751 observed
copies on A. Paired throughput changes were small and varied by worker
count. M39s EXISTS / GAP. The latest allocation stacks identify result
row construction and UPDATE candidate staging as the next large sources.
Investigate a prepared result sink for unordered direct projections and
reuse staging buffers where validation and rollback permit it. Check
all formatted output bytes, early errors, constraints and snapshots.

M39s design. C project writes contiguous result cells and find_order
locates a single position before projecting. Share the generated filter
loop between batch text replies and typed query consumers. Keep a
reusable row-position vector on each worker, detached from table borrows.
Use one comparator and stable tie handling for owned rows and projected
positions. Apply first-only selection before projecting. Feed typed
callers their owned rows and batch callers a single formatted buffer
using the existing Value writer. Test NULLs, mixed keys, aliases, ties,
UTF-8, empty and wide results, statement isolation, both count paths
and rollback. Measure allocation scaling before and after, then compare
strict prepared execution with b138820 and the frozen Clang reference.

M39s EXISTS / HAVE for projection. All ordered, count and unordered
workload outputs matched. M39t EXISTS / GAP. Investigate the remaining
10,100 update callback allocations and 5,444 outer update allocations
using the prepared execution baseline. Preserve staged visibility,
key validation and undo of repeated writes on failure.

M40f. Synchronize at most ten pending inactive files together. Measurements
showed that staging writes alone did not shorten the ten-file wait. Use
scoped helpers with the caller handling one file. If a helper cannot start,
sync that file on the caller. Bound open handles, join every started
worker and propagate any sync error before touching the next group.
Synchronize both replica directories only after the final file group.
Keep CURRENT.next, rename, initialized and the root sync in their existing
order. Do not change the file format, snapshot validation, serialization
conflict rule or commit acknowledgement. Exercise a failed fsync within a
multi-group transaction, post-failure promotion and a new cold restart.
Verify syscall order and concurrency, both seeded workloads, backup and
Docker recovery. Keep durable rates separate from SQL versus C.

M40f EXISTS / HAVE for bounded file sync, descriptor and helper fallback,
failed group recovery and ordered publication. Both workload seeds and
Docker kill tests passed. M40g EXISTS / GAP. Exercise failures during
each directory barrier and after rename, including an uncertain reply.
Test device and power loss separately. M40d remains open for resource
budgets. High contention still requires retries on disjoint writes.

M39t design. Keep the emitted UPDATE loop, old-row expression evaluation
and current-version uniqueness proofs. If no uniqueness, CHECK or foreign
key comparisons remain, stage assigned cells in one worker-owned buffer,
sharing NOT NULL and primary-key presence checks with the full validator.
For a repeated column use the last assignment, with every expression
reading the original row. Other updates retain staged full-row validation.
Apply both forms only after all matches validate. Invalidate changed keys
and packed projections and preserve the order of cell and row before-images
in one reverse undo log. Test stable row and string buffers, old values
during swaps, repeated assignments, NULL failure, live index refresh,
mixed rollback, appended rows and snapshots. Limit prepared update
allocation counts across cardinalities. Compare both seeds with 047b6c1
and optimized Clang. Keep worker launch, validated writes, undo and replies
inside the execution measurement.

M39t EXISTS / HAVE. Both datasets matched, all 90 pairs improved and
all three prepared update probes used 45 allocations. M39u EXISTS / GAP.
Apply the C reference's checked dense ID lookup to general numeric
keys. Measure the 5,414 index vector growth calls. Retain mixed types,
duplicates, precision collisions, appends, invalidation and packed counts.
M39v EXISTS / GAP. Investigate 3,600 UPDATE and 1,000 INSERT reply buffer
requests, plus version-token cost. Preserve response and snapshot semantics.

M40g design. Use the existing failover Cluster and standby readiness
handshake at generation 2. Trace only the private restarted writer and
inject EIO at the two replica directory syncs, temporary manifest sync,
rename and root directory sync. Check the exact syscall target and
require disconnect and primary exit. On promotion require the previous
two-table state up to and including failed rename. After successful
rename require both new values on this mounted filesystem. In each case
commit a subsequent update and verify both tables on cold restart. Run
as an explicit Linux strace test without production fault hooks.

M40g EXISTS / HAVE for the five mounted-filesystem publication failures.
M40h EXISTS / GAP. Verify abrupt device or host power loss on an isolated
test target. Host failure, storage loss and independent fault domains are
outside the existing same-host failover guarantee.

M39u design. Inspect actual column values when building a versioned
numeric index, inside the execution timer. For strictly consecutive exact
integers keep the first key, length and a single borrowed position. For
other exact integer keys spanning at most the row count, use a prefix
sum over counts and one ordered array of row positions. Bound allocation
by cardinality, preserve duplicate order, count only occupied keys and
represent empty buckets exactly. Reject fractional and inexact IDs before
offset arithmetic. Retain the existing numeric hash and scan paths.
Continue a consecutive append cheaply. On layout change convert once to
the ordinary appendable index. Reuse version invalidation, packed groups
and generated residual predicates. Test control probes, footprint, gaps,
precision, NULLs, mixed values, append, key changes, rollback and all
existing prepared warehouse and durability controls.

M39u EXISTS / HAVE. Both seeds matched the prepared and durable oracles.
The lookup index used 14 allocation or growth requests versus 5,472 on
the original A trace. M39v remains open for version changes and replies.

### M40h — Abrupt guest power loss

COMPOSITION / GAP. Reuse the real HA server, SQL client and M40g
pre-publication barrier in a private ext4 guest. Require a negative
control for a wrong generation. Kill the VM with a live uncommitted
writer, with the manifest blocked before publication and after a successful
commit reply. Boot the same image after each cut and check generation,
exact balances and ledger IDs. No host disks, mounts, networks or services
are test targets. Physical device power loss remains a separate gap.

M40h COMPOSITION / HAVE. Four boots with three transaction cut points
passed on the local Ubuntu kernel. The wrong-generation case failed
on boot two. GAP remains for device failure and independent host loss.

### M39v — Preserve exclusive table allocations during writes

EXISTS / PARTIAL. The one-worker trace attributes 1,800 allocations
to table_mut. Verify with pointer stability on an exclusively held
table, with and without cached indexes, across update and append.
Release only local matching weak tokens before make_mut. Keep only
indexes covering unchanged keys, clear packed values and refresh them
on the resulting version. External weak references, snapshots, rollback,
key changes and unrelated tables require independent checks. Re-run
the same fully prepared C comparison and allocation probes. Reply
formatting remains a separate milestone.

M39v EXISTS / HAVE. Original pointer regression now passes, including
multiple local indexes, separate weak observers, savepoints and rollback.
Execution allocations dropped, with no consistent timing gain. M39w
remains open for owned reply buffer growth. Parity with indexed C and
production qualification remain open.

### M39w — One owned buffer per affected-row reply

EXISTS / PARTIAL. The C worker writes typed results without per-result
growth. Keep SQL's owned text contract. Reuse mutation::Kind and the
result_header preallocation pattern for all three DML counts, including
MERGE parts, RETURNING and joined writes. Verify zero, one, multiple and
maximum counts. Add a fully prepared allocation regression for mixed
replies at three batch lengths. Compare the same two frozen traces and
Clang executables with all SQL preparation excluded, then rerun recovery.

M39w EXISTS / HAVE. The mixed write regression now has 8, 10 and 14
growths. Stack attribution confirms one allocation for each of 2,300
DML replies. M39x GAP for native candidate and projection call overhead.
Indexed C throughput and production readiness remain open.

### M40d1 — Bound successful HA reply payloads before commit

COMPOSITION / GAP. Apply a per-request UTF-8 byte limit on the primary
before keeping a transaction or committing it. Default to 64 MiB with
ORACLE_MAX_REPLY_BYTES on each member. Keep transaction control and
diagnostic messages usable after an error. Reuse the session and worker
capacity primitive for concurrent reply accounting. Count batch newlines
once. Reject the entire request and require ROLLBACK in an explicit
transaction. Guard native projection, general result formatting, VALUES
and INSERT RETURNING while writing. Check other successful replies at
the transaction boundary. Preserve unlimited embedded SQL and the
prepared benchmark. Test exact sizes, one byte over, UTF-8, two workers,
invalid startup settings and cold restart. This bounds returned payload,
not intermediate row sets, peak memory, retained snapshots or time.

M40d1 EXISTS / HAVE for the successful HA SQL payload. Checked the
inclusive byte boundary in both worker orders and after restart. M40d2
GAP for execution deadlines, cancellation and memory held by intermediate
results, in-flight worker buffers and retained snapshots. M39x also has
an observed overhead in the shared output writer for unlimited sessions.

### M39x — Specialize result writing by output policy

EXISTS / PARTIAL. The 15-pair formatter result regressed 14.37% with
the HA writer. Count visits to the budget check in tests for ordinary
and directly projected prepared SELECT. Share one header and field
layout through fmt::Write generics. Use String for unbounded output
and keep the budget on HA responses. Compare every byte and test every
prefix limit below a UTF-8 result. Recheck the frozen workload, paired
standalone rendering, native publication, placement and recovery.

M39x EXISTS / HAVE for writer selection and checked-output equivalence.
The full workload changed in opposite directions on the two seeds.
M39y EXISTS / GAP for the time spent building indexes, checking surplus
candidates and ranking pending orders. Compare the first lookup with
subsequent prepared probes and separate index construction from residual
evaluation. Check the observed 10:1 ORDER_LINE candidate ratio against
the composite layout in reference.c. Preserve table order, version
invalidation, native predicates and rollback. M40d2 remains open.
M39z EXISTS / GAP for I12. Isolate the materialized number formatting
regression independently of the direct prepared projection improvement.

### M39y — First matching row in an ordered equality group

COMPOSITION / PARTIAL. The trace found 21,971 candidate visits for
100 pending-order requests on A. The C worker keeps a preordered queue.
Use the existing equality proof for pure predicates, the projection's
resolved slot and Value::numeric_key for a finite single ORDER BY key.
Check the current candidate sequence in table order before the native
loop, without allocating or retaining any proof across writes. Exit the
native filter loop after the first matching row only for FETCH FIRST 1
with proven order. Preserve source order on ties. Retain full selection
and ranking for scans, unproven order, multiple keys and NULLs. Check
predicate visits, exact results and changed ordering after updates and
append. Rerun the instrumented timing breakdown, prepared comparison,
placement, faults and cold recovery.

M39y EXISTS / HAVE for verified native first-match selection. Both
traces matched the independent winner oracle. M39z GAP covers integer
formatting in materialized and projected output. M39aa GAP covers
the measured ORDER_LINE index build and composite candidate cost.
I13 and the M40d2 resource limits remain open.

### M39z — Direct integer result conversion

COMPOSITION / PARTIAL. I12 measurements show an isolated regression
in formatting numeric rows. Test for generic write_fmt dispatch while
checking every output byte against Rust's reference formatting. Reuse
the locally available itoa stack buffer for signed integers, exactly
representable whole floats, header counts and affected-row counts.
Retain the standard formatter for negative zero, fractions, large floats
and non-finite values. Exercise signed bounds, transitions between digit
lengths, short buffers, RETURNING and prepared native projection. Run
paired comparisons against M39y, M40d1 and the pre-budget M39w formatter,
plus the existing workload and recovery gates.

M39z EXISTS / HAVE. General integer-format calls fell to zero. Both
materialized formatting and prepared projection beat all three prior
versions on the paired 1,024-row cases. I12 is resolved for these
fixtures. M39aa EXISTS / GAP for the first ORDER_LINE lookup and
surplus residual checks. I13 remains open for signed INSERT values
during strict preparation. M40d2 remains open for query resource limits.

### M39aa — Compact equality lookups on two columns

COMPOSITION / PARTIAL. The hand-coded reference uses the district
and order together. Bind the first two different numeric equalities
in a pure conjunction via RowCtx. Keep the original residual predicate
and share the existing grouped and direct layouts. Pack two checked
i32 coordinates during one pass over live rows. Use zero-based offsets
within the observed rectangle only if its checked area is at most
twice the row count. Outside that range, or for unsupported values,
use the existing single-column path. Preserve source order for duplicate
pairs. Invalidate on either coordinate change. On first append convert
the retained index to the growable primary buckets. Never use a pair
to prove uniqueness of a single column or to pack a single-key count.
Check dense and sparse pairs, malformed rows, overflow, stable ties,
either side of equality, fallback, updates, snapshots, append and
rollback. Compare identical fully prepared workloads, cost probes,
container kills, publication faults and cold recovery.

M39aa EXISTS / HAVE for dense pairs and fallback. Residual candidates
fell by 90% for order lines and customer lookups. M39ab EXISTS / GAP
for signed numeric constants in strict prepared INSERT (I13). M39ac
EXISTS / GAP for cold index construction, temporary coordinate storage
and reuse after append. M40d2 and production qualification remain open.

### M39ab — Signed numeric constants in VALUES

I13 EXISTS / GAP. Parse the whole item with the existing precedence
rules. Only a single unary sign on an integer or floating literal can
become a typed literal. Preserve negative zero and check integer
negation. Pass compound expressions untouched to their current path.
Reuse Insert::bind and the native mutation kernel. Neither preparation
nor dropping a batch may change a row. Compare ordinary and fully
prepared results, exact stored types, duplicate rollback, one and two
workers, measured reply costs and both frozen warehouse traces.
Use the existing recovery and reference checks. Track large integer
projection precision independently of signed literal storage.

M39ab EXISTS / HAVE for signed numeric VALUES, strict INSERT and
recovery. I14 EXISTS / GAP for wide integer comparisons, mutations,
projection and order. Resolve it before M39ac. Candidate hash collisions
must reach an exact typed comparison. Exercise signed pairs, a shared
template with changing literal sizes, mixed floats, indexed groups,
COUNT, FETCH FIRST, rollback and recovered rows. Also retain M39ac
for construction and append costs, M40d2 for bounded query resources
and the production qualification gaps.

### M39ab1 — Exact integer inputs to native SQL and PL/SQL (I14)

- EXISTS / GAP. The numeric ABI currently rounds adjacent integer
  literals, parameters and cells. Keep index keys as lossy candidates,
  and use the existing typed native ABI for wide integers starting at
  magnitude 2^53. Classify parameterized kernels so binding order cannot
  change the ABI of another statement. Keep the direct plan eligible.
  Apply the same admission rule to the numeric PL/SQL compiler.
- EXISTS / GAP. Compare mixed integer and floating values without
  discarding the low bits of an integer on a rounded tie. Preserve wide
  integers in projections. Count and ordered shortcuts have no residual
  comparison, so require safe keys, measures and bounds before using them.
- EXISTS / PARTIAL. Reproduce both signs, adjacent and endpoint pairs,
  a mixed float, a column join, hashed IN, COUNT in groups of 64, stable
  FETCH FIRST, DML, rollback, typed PL/SQL and stored values after
  recovery. Test both orders of template reuse and validate exact rows
  through the HA client. Recheck all prior hardware, correctness, cost
  and throughput gates. The prepared execution timer stays unchanged.

M39ab1 safety follow-up. Typed integer arithmetic can now see i64
endpoints that the floating frame previously rounded. Reuse the SUM
conversion from i128 for exact intermediates with existing floating
promotion outside signed 64-bit storage. Exercise overflow, minimum
negation, division, MOD and mixed subtraction through live SQL first.

### M39ab2 — Reusable replies and direct projection (next round)

- EXISTS / PARTIAL. The direct SELECT plan borrows table cells and the
  worker clears its selection vector without releasing capacity. The
  unconditional position pass and second projection loop still touch
  every hit. Compare a fused unordered output loop with this baseline,
  retaining positions for ORDER BY and stable FETCH semantics. Account
  for the row count header without shifting every output byte.
- COMPOSITION / GAP. Worker replies now own one String per statement.
  Reuse bounded caller or session storage across executions. Consider
  one growable UTF-8 buffer per worker, written ranges in statement
  order, and an API borrowing those ranges until the next use. Keep
  the owned API available. Avoid an extra HA join copy when practical.
- EXISTS / GAP. Measure actual clearing and copy calls, inspect generated
  assembly and test cold versus reused capacities. Reset lengths and
  written ranges, preserve NULL versus empty fields, and verify stale
  bytes cannot escape after a shorter result, failure or rollback.
  Compare prepared execution on both seeds with identical text, budgets,
  CPU masks and Clang controls. Report the cost of any final materialization.

### M39ab3 — Cache locality and synchronization (after reply reuse)

- EXISTS / PARTIAL. Compare cache-sharing placements with the original
  CPU masks for both C and already prepared SQL. Attribute row visits,
  copied bytes, lock attempts and contention by phase. Check counter
  availability before drawing conclusions about cache misses.
- EXISTS / GAP. Review worker-private storage, cache-line sharing and
  repeated atomic updates. Inspect JIT caches separately from execution,
  and measure HA publication independently. Prefer exclusive ownership
  or per-worker aggregation. Use release and acquire ordering or fences
  with a documented atomic handoff only when it preserves synchronization.
  A fence alone does not serialize writers or persist database pages.
  Recheck data races, failed writers, recovery and throughput.

M39ab1 EXISTS / HAVE for I14. M39ab2 and M39ab3 remain open in the
requested order. I15 EXISTS / GAP for the measured ordered first-row
slowdown. M39ac and M40d2 remain open, as do the language compatibility,
hardware NUMA and production qualification gaps.

#### M39ab2a — Worker storage and wire replies

First isolate the effect of the reply representation. Precompute the
worker and local ordinal per SQL statement during binding. Append complete
UTF-8 fields and typed mutation counts to one String per worker, recording
only statement end offsets. Borrow the ordered slices from caller-owned
storage. Keep the owned return API and measure its final copy. Reuse one
pool per HA connection with a 1 MiB idle retention ceiling. Preserve the
shared payload budget and commit check, then send bounded vectors of
slices. Verify short writes, growth, order, failed batches, exact-length
limits and fresh versus warm allocation counts. M39ab2b will isolate the
cost of removing the unordered selection pass before M39ab3.

#### M39ab2b — Row layout and scan fusion

- EXISTS / PARTIAL. The general pipeline and the typed result already
  share Vec<Vec<Value>>. Value carries NULL or the runtime type inline
  and owns text. RowCtx accepts a slice of Value. Direct batch text
  instead borrows table cells and writes the final wire representation.
  Keep direct streaming when no typed intermediate is required.
- COMPOSITION / GAP. Test a shared schema and typed row view for required
  materialization. Put validity words first, one bit per column, then
  fixed slots and offsets into a reusable text arena. A zero validity
  word means all NULL. Build each word in a register and store once
  for sequential output. Reset only the header for sparse writes.
  Distinguish valid empty text from NULL and represent mixed runtime
  types without lossy conversions. Do not bypass Rust drops for owned
  strings or expose uninitialized bytes. Preserve the current SQL and
  HA wire format and any rows still borrowed by consumers.
- NEW / GAP. Compare actual reset and full execution costs at widths
  1, 8, 16, 63, 64, 65 and 128 with dense, sparse and all-NULL rows.
  Verify text growth, short reuse, errors, wide integers, joins,
  ordering and identical final formatting. A 64-column validity mask
  takes 8 bytes per row, versus 64 separate byte flags. That is a
  layout calculation, not a measured saving against Value. Benchmark
  the existing typed path and the direct text path separately.
- EXISTS / GAP. Compare unordered scan-to-output code with the selection
  pass using full scans and index hits. Preserve row-count headers,
  bounded writes, exact output and ordered FETCH. Recheck I15 separately.
  Continue to M39ab3 for cache and synchronization.
- COMPOSITION / PARTIAL. Retain the backing batch while a consumer has
  a row or column view. Forward row IDs and projection slots for filters,
  permutations and repeated columns. Use offsets into the owner for
  text. Materialize computed fields or snapshot-dependent values before
  their inputs can change. The HA sender already gathers borrowed slices
  with writev. Extend that path for stable spans rather than flattening
  an intermediate. Keep owners through all partial writes and release
  on completion or disconnect. The existing text protocol still requires
  numeric formatting and delimiters. Measure forced encoding separately
  from payload copies and do not claim kernel zero-copy from writev.

M39ab2a COMPOSITION / HAVE for caller-owned replies, session retention,
wire scatter/gather, negative allocation controls and owned-copy costs.
M39ab2b and M39ab3 remain open. I16 EXISTS / GAP for cold projection
and isolated UPDATE elapsed time. I15 remains open against 401cbff.
M39ac, M40d2, the PL/SQL gaps, physical multi-socket validation and
production qualification remain outside this milestone.

#### M39ab4 — Network receive feasibility

Inspect the deployed kernel configuration, physical adapter queue and
header split settings and read-only netdev capability attributes. Compare
the upstream TCP, io_uring ZC Rx and AF_XDP receive paths before selecting
an API. Separate the current local SQL transport from remote TCP. Do not
change production interfaces or substitute a userspace TCP implementation.

#### M39ab4a — Borrow contiguous Unix socket requests

- EXISTS / PARTIAL. The header reader can already hold the full body.
  Use a scoped callback to validate and borrow those bytes, consuming
  exactly the declared body after processing. Leave pipelined input
  untouched. Keep the zero-byte case independent of following input.
- COMPOSITION / GAP. A fragmented request must handle splits inside
  UTF-8. Retain one bounded session String for the incomplete case.
  Read at most the declared bytes. Do not reserve a large allocation
  solely on an untrusted header. Drop oversized scratch after use.
- COMPOSITION / GAP. Use the existing write-all-vectored logic to submit
  header and body together from the batch CLI. Verify short writes,
  interruption, truncation, malformed UTF-8, pipelining, pointer alias,
  rollback, recovery and syscall count. Do not change the wire bytes.

M39ab4 assessment EXISTS / HAVE for the local adapter and Linux receive
paths. M39ab4a COMPOSITION / HAVE for direct Unix request borrowing,
fragmented reuse and vectored submission. The current wired NIC reports
no TCP data split and only one XSK zero-copy segment. Remote SQL, any
opt-in descriptor protocol, M39ab2b typed layout and M39ab3 cache and
synchronization work remain open. No hardware settings changed.

#### M39ab2b.1 — Stream unordered projection from native scan sites

- EXISTS / GAP. The C point lookup projects the matched cell while the
  native SQL scan pushes a position and later revisits it. Preserve
  the current predicate and live index probe. Emit a native loop with a
  width-specialized projection on each hit. Assert the unordered typed
  and reply paths leave the position vector empty. Keep the stable
  ordering and COUNT kernels independent.
- COMPOSITION / GAP. Write the SELECT header on the first match. Bound
  the maximum digit width by the live candidate count. Patch only the
  decimal field after the loop and exclude unused leading bytes from
  the borrowed range and the payload charge. Verify exact and one-byte
  short budgets over multiple statements, different digit widths,
  Unicode and rollback. Never move the rest of a formatted result.
- EXISTS / PARTIAL. Compare cold and warm projection and the two prepared
  traces against M39ab2a and Clang. Exercise every direct width, full
  scans and indexed candidates. Evaluate compact validity masks separately
  for operators requiring materialized rows. Do not make direct text
  results build typed intermediate rows to use the new representation.

#### M39ab5 — Shared memory for local clients

- COMPOSITION / GAP. Compare the current vectored Unix stream with a
  negotiated shared-memory reply path. Write directly to a bounded
  mapping, keep the standard stream for existing clients and benchmark
  the crossover on small and large payloads. Keep the SQL wire format.
- NEW / GAP. Validate descriptors, offsets, lengths and ownership before
  reading. Prevent writes by the peer while data is being read. Account
  for mappings per session. Test concurrent readers, backpressure, slow
  consumers, process death on both sides, cleanup and commit uncertainty.
  Exclude live tables and unrelated pooled bytes from the shared mapping.

##### M39ab2b.1 follow-up — End the loop on the last candidate

The first fused build reduced warm projection scratch but lost 2–3%
on single-worker point-heavy replays. Its candidate helper still calls
the iterator indirectly. Instrument actual entries per generated site.
Require one invocation for an indexed hit or residual miss and one per
candidate on a scan. Preserve empty input and count-width behavior.
Expose the existing store iterator as a concrete exact-size type so the
scan can finish the header on the final candidate. Remeasure before
selecting a final build.

M39ab2b.1 EXISTS / HAVE for fused full and indexed unordered projection,
count correction, limits and rollback. COMPOSITION / HAVE for the row
layout experiment. The leading mask wins on sparse rows when scanning
set bits. Dynamic masks did not improve the dense control. M39ab2b
remains PARTIAL for typed intermediates and shared result ownership.
M39ab3 GAP includes I15 and I16, contiguous access, worker placement
and ownership-based synchronization. M39ab5 GAP includes the local
transport comparison and a safe publication protocol. M39ac cold index
costs, M40d2 memory limits and production qualification remain open.

#### M39ab5a — Measure local process handoff before choosing a protocol

- EXISTS / HAVE. Use the checked reply bytes from the prepared workload
  and the existing local stream framing. Test a single contiguous body
  first, with a reused client buffer, blocking partial reads and no join.
- COMPOSITION / GAP. In an isolated Linux harness transfer an immutable
  sealed file per reply and a session mapping with one outstanding
  message. Keep descriptors on Unix sockets and check their count, seals,
  lengths and mutability. Try the client writing, shrinking or growing.
  Check death before and after publication. No production protocol change.
- NEW / GAP. Measure alternating payloads and sizes including short
  replies, a complete verified batch and larger aggregates. Include
  producer copy, acknowledgement, every client byte and all per-reply
  setup in the timing. Report session setup separately. Compare workers
  sharing a cache and on distinct caches. Exclude SQL execution.

M39ab5a COMPOSITION / HAVE for the transport experiment. Reuse reduced
warm latency, and a fresh sealed file never won. M39ab5b GAP for a native
opt-in session with explicit completion, resource limits and live tests.

#### M39ab5b — Opt-in Linux mapped replies

- COMPOSITION / GAP. Off by default. ORACLE_SHARED_REPLY_BYTES enables
  one 64 KiB to 16 MiB slot per admitted session. Require --connect with
  --shared-replies on the client. Only the initial @shm 1 line can
  negotiate the mapping. Fail before sending SQL if unavailable. Legacy
  clients, successful payload byte limits and worker execution stay intact.
- NEW / GAP. Create an anonymous Linux memfd. Allocate the full slot,
  map the producer first, seal size and future writes and disallow added
  seals. Pass one descriptor with SCM_RIGHTS, validate the marker,
  truncation, seals and size before read-only mapping, and close both
  descriptors. Reject missing or additional descriptors. Use the upper
  length bit for mapped responses, require a one-byte acknowledgement
  before reuse, enforce existing socket timeouts and close on failure.
- COMPOSITION / GAP. Copy finalized replies at least 64 KiB up to the
  negotiated size, including separators, directly from the existing
  borrowed parts. Keep small, oversized and error responses inline.
  Use raw write to stdout without constructing a Rust reference to
  externally writable bytes. Keep errors, rollback, timeout, SIGKILL and
  commit uncertainty semantics. Verify Linux kernel permissions, client
  output, ACK stalls, independent sessions and a repeated native run.

M39ab5b COMPOSITION / HAVE for bounded opt-in mapped replies, explicit
ACK, rejection, fallback for out-of-range payloads and recovery tests.
The service copies from authorized results only. Direct generation into
an already visible slot remains excluded because the recipient can see
pre-publication bytes. M39ab5 PARTIAL for eliminating the server copy.
GAP for immutable, privately produced output with amortized publication
and for accounting across mappings retained by untrusted peers. Trusted
local clients remain a deployment prerequisite. Keep the default stream
for pipes. Other open items include M39ab3 cache and synchronization,
M39ab2b sparse typed intermediates, M39ac cold indexes, M40d2 memory
accounting and the PL/SQL gap registry.

#### M39ab3c — Remove the per-payment C lock

- EXISTS / GAP. The hand-written C reference uses 100 warehouse mutex
  pairs for 100 independent payments. Check actual attempts, system calls
  and worker boundaries on both verified traces. Replace the shared update
  with a signed 64-bit subtotal per worker and one reduction after the
  existing payment barrier. No later operation observes this column.
  Retain per-customer, district and history changes and all ordering.
- COMPOSITION / GAP. Validate all worker counts through 16 including
  empty district assignments. Check reference symbols and all outputs,
  perturb payment amounts, exercise sanitizers and both profiling seeds.
  Alternate old and optimized indexed C at 1, 2 and 4 workers. Compare
  with execution of the current already-prepared SQL on identical inputs.
  Keep the worker launch, barriers, reduction and join inside the timer.

The wrapper diagnostic reported 100 application mutex entries and
242–386 yields per four-worker replay. Keep acquire/release on every
dependency. On x86 use a small bounded pause loop before yielding, and
verify progress with all workers sharing one CPU as well as distinct
cores. Compare a mutex-only change separately to isolate the wait policy.

M39ab3c COMPOSITION / HAVE for the C payment reduction. Dropped the
pause-loop experiment after lower four-worker throughput. Retain
acquire/release on the order chain. M39ab3a GAP for unnecessary SQL
index version traffic and the lifetime of worker-private indexes.

#### M39ab3a — Scope indexes to live worker groups

- EXISTS / GAP. A hit builds a short-lived Weak before looking for an
  equal retained token. Rust's Arc::downgrade and Weak::drop issue
  atomic updates. Compare Weak::as_ptr directly with Arc::as_ptr while
  holding the strong table borrow, as detach already does. Only create
  an owning token when inserting a successful build. An expired weak
  allocation cannot be recycled while the token exists. Keep cleanup of
  stale entries on a miss and preserve cleanup in mixed-index caches.
- COMPOSITION / GAP. A worker executes each table's complete group once.
  At group transitions release the finished group's private lookup data
  through the native emitter, retaining the index vector capacity. Keep
  undo, ordered results, transaction state, general session lookup and
  row storage independent. Do not clear lookups for individual probes.
- EXISTS / GAP. Run point, miss, mixed-version, ordered residual, payload
  and key mutation, grouping, error and rollback tests. Verify actual
  token creations and strong checks in isolated diagnostics on both
  seeds. Compare against 4110426 and the retained optimized C on the
  two physical masks. Keep compiler, binding and diagnostic clocks out
  of measured prepared SQL execution. Recheck recovery and admission.

M39ab3a EXISTS / HAVE for borrowed identity on warm hits, lifetime of
private worker indexes and matched measurements. M39ab3 PARTIAL.
Version refresh after writes, the single-use bindings and worker load
imbalance still cost time. The four-worker balanced repeat was flat.
I15 and I16, M40d2 execution resource limits, PL/SQL feature coverage,
physical multi-node testing and production qualification remain open.

#### M39ac1 — Cold grid construction

- EXISTS / GAP. The C driver walks a contiguous array and computes a
  line position directly. Grid::build must verify every coordinate in
  separately allocated SQL rows. A diagnostic attributed over 300 µs of
  each first ORDER_LINE build to reading the pairs. Reuse the current
  grid and release replay to compare several lookahead distances against
  an unhinted loop in an isolated build. Use only in-bounds primary
  column addresses. Keep row order, secondary keys, dense shape checks,
  exact arithmetic and the grouped and hash fallbacks.
- COMPOSITION / GAP. Check exact reads, replies and final database on
  the unchanged workloads, alternating order and CPU sets. Measure
  key extraction independently from whole execution. Require end-to-end
  confirmation before retaining an optimization. Account for smaller
  tables and cache-warm regressions as well as the first grid load.

I17 EXISTS / GAP for standalone numeric formatting. Isolate placement,
writer and conversion costs. Avoid changing the faster prepared projection
path based only on the standalone measurement.

M39ac1 trial decision. Eight rows minimized median key extraction time
in all eight combinations of workload, worker count and CPU mask.
Use a checked primary-cell reference from the row eight positions ahead
on x86-64. Keep the existing conversion and fill order unchanged. An
absent future cell must only skip the hint. Check short, incomplete and
wide rows, repeated slots, original scan order and missing keys. Verify
the emitted instruction in the release lookup and remeasure fresh SQL
against 0fc54f4 with preparation separate. Leave non-x86 code unchanged.

M39ac1 EXISTS / HAVE. Retain eight-row lookahead after the checked
instruction, both placements, matched prepared comparisons, small
warm tables and snapshot tests. The diagnostic variant switch and
timers are excluded from the engine.

- M39ac2 EXISTS / GAP. Measure elapsed and CPU time for each worker,
  especially the 2,100-statement STOCK group. Separate destruction of
  single-use expression data, primary-key probes, validation, mutation,
  undo and output. Preserve per-key SQL order and full rollback. Measure
  first-use and reused indexes separately, including append invalidation.
- M40d2 COMPOSITION / GAP. Bound intermediate memory and execution time.
  Investigate durable contention separately from volatile throughput.
  I15, I16, I17, language coverage, physical multi-node qualification
  and recovery beyond one host remain open.

#### M39ac2a — Shared expression kernels and private arguments

- EXISTS / GAP. The first worker owns every STOCK statement. In the
  isolated four-worker probe, destroying 1,000 update predicates and
  assignment vectors took longer than running the update kernels. The
  C worker reuses its direct operation and stores compact operands.
  Inspect the prepared SQL binder, numeric code, typed code and the
  allocator control. Remove repeated allocation of numeric frames,
  schema slots and typed argument vectors on common parameterized sites.
- COMPOSITION / GAP. Store both immutable native kernels and the bound
  slots in the existing per-shape Arc. Preserve local scalar ownership
  outside template matching. For up to two typed literals and four
  numeric slots keep independent inputs in the binding. Use dynamic
  storage for larger expressions. The numeric call must check frame
  capacity before invoking its machine code. Preserve precision and
  NULL exits, text ownership, typed native argument order and limits.
- EXISTS / GAP. Reproduce per-statement frees in the allocation probe
  before implementation. Verify varying literal count and frame width,
  including spill and both sides of the wide-integer boundary, alternating
  typed and numeric rows, post-binder lifetime, snapshot edits, rollback,
  reordering and recovery. Run the isolated worker profile again. Use
  the same 20c2ace inputs and Clang controls for prepared release timing.

M39ac2a EXISTS / HAVE for template reuse, checked private frames, the
cleanup guard and the profiled execution path. Record the signed row
changes separately from the gains on warehouse statements.

- M39ac2b COMPOSITION / GAP. Resolve the full-scan slowdown. The old
  two-column projection is faster in all 60 pairs for cold and warmed
  output. Compare forcing the numeric helper inline with grouping
  immutable kernel metadata into one object. Use the existing per-row
  JIT, checked length, typed exits, cost runner and disassembly. Do not
  lower the frame check or change precision. Then isolate ORDER_LINE
  staging, undo and index work on the new longest worker.
- M40d2 COMPOSITION / GAP. Intermediate data, retained transaction
  snapshots and execution deadlines still need resource limits.
  Durable writer contention, PL/SQL compatibility, physical multi-node
  scaling and recovery from loss of the shared host remain open.

#### M39ac2b — Inline the checked numeric call

- EXISTS / GAP. The 246af59 prepared expression passes two stack
  arguments on every numeric visit. The compact-metadata experiment
  did not consistently improve the row controls. Forced inlining
  improved both placements against a matched scratch build.
- COMPOSITION / GAP. Reuse Prepared::evaluate and inline only that
  private implementation. Check the old release for an out-of-line call
  before changing source. Run the same test and row controls on the
  actual optimized release. Verify both wide and narrow numbers, NULL,
  typed fallback, oversize frames, rollback, durable replay and the
  mapped reply protocol. Retain only a measured improvement.

M39ac2b EXISTS / HAVE for the checked numeric fast path, both release
placements, typed exits, the two reply modes and crash recovery. The
retained helper no longer costs an additional call per numeric row.

- M39ac2c EXISTS / GAP. Profile the ORDER_LINE group after inlining
  and separate staging, constraints, output and undo before changing
  work assignment. Repeat the variable four-worker placement with CPU
  scheduling diagnostics. Preserve dependency and error order.
- M40d2 COMPOSITION / GAP. Bound intermediate allocations and retained
  snapshots, add safe deadlines and address independent durable writer
  contention. Per-host failover does not protect against host loss.
  PL/SQL coverage, physical multi-socket qualification and storage
  failure testing remain open.
- I15 EXISTS / HAVE for the original ordering baseline. I16 and I17
  EXISTS / GAP for the owned full update and standalone formatter.
  Compare owned and borrowed execution in the same binary before
  deciding whether to change reply ownership.

#### M40i — Avoid stale autocommit write snapshots

- EXISTS / GAP. A live six-session test blocked the publication file
  lock on a disposable database. The separate reader completed, but
  42 of 60 concurrent autocommit requests failed with ORA-08177.
  The four-client durable driver saw 771 and 845 retries in 600 requests.
- COMPOSITION / GAP. Reuse the complete-frame parser, ordinary SQL
  lexer, batch dependency proof, worker admission and publication
  protocol. Admit standalone INSERT, UPDATE, DELETE and MERGE before
  taking the snapshot. Parse independent batches first and admit writes
  before creating their private store. Keep explicit statements on their
  original snapshot. Explicit and other implicit writers join the same
  queue at commit and must still validate their original generation.
  Hold no turn during client I/O, mapped acknowledgements or explicit
  transaction think time. Preserve reader progress during publication.
- NEW / GAP. Bound waiters by admitted sessions. Use a short mutex
  around FIFO handoff, one standard OnceLock wakeup per waiting writer,
  no allocation when idle and a drop guard for errors and unwinding.
  Keep the fail-stop publication boundary independent of scheduling.
  Neither an SQL statement nor a failed commit may be silently replayed.
- EXISTS / GAP. Verify concurrent mixed writes with exact returning
  values, read isolation, rejected stale writes, guard release after a
  failed statement, budget and parser rejection, and cold recovery.
  Use both frozen workloads at 1/2/4 clients. Require zero serialization
  retries for the independent autocommit batch workload. Verify all
  original reads and all nine tables. Recheck the prior prepared volatile
  SQL and Clang results separately from durable client rates.
- M40i admission correction. A live probe with one extra worker
  reproduced ORA-00020 on a concurrent two-worker reader. Release the
  parser reservation before waiting and reacquire it before binding.
  Require the rejected writer to leave no private change, release its
  turn and let the next writer continue. Keep mapped delivery outside
  writer admission and test it with a deliberately delayed ACK.

M40i EXISTS / HAVE for FIFO admission, fresh autonomous snapshots,
worker release, read progress, error cleanup and explicit conflicts.
Both independent client traces passed without serialization retries.
Queueing increased median latency. Keep throughput, p99 and median as
separate acceptance measures.

- M40j COMPOSITION / GAP. The first NewOrder wrote 1.35 MB through
  eleven file writes. Isolate copy-on-write cost, table encoding and
  directory barriers. Evaluate bounded append persistence for the
  ORDER_LINE pattern using the same general table machinery. Require
  consistent backup, fallback from a corrupt copy, compatible restart,
  publication fault injection and power recovery. No barrier may be
  removed without crash-safety evidence.
- M40d2 COMPOSITION / GAP. Bound intermediate and retained snapshot
  memory, queue waiting and execution time. A complete autocommit
  request can publish after its connection closes.
- M39ac2c EXISTS / GAP. Continue prepared SQL work on staging, undo,
  full updates and standalone formatting. Physical multi-socket
  validation, host loss and PL/SQL coverage remain open.

#### M40j — Bounded append publication

- COMPOSITION / GAP. Reproduce bytes at the Unix client and check an
  unchanged full image across three appends. Keep OR01 for full images.
  OR02 references one immutable full image plus at most one cumulative
  row suffix per table. Alternate suffix slots independently. Keep the
  old catalog, base and live suffix untouched until CURRENT commits.
  Check all metadata and every prior stored value exactly, including
  float bits. Use only bases at least 32 KiB, with encoded suffix at
  most a quarter of the base. Otherwise switch full slots and reset.
- EXISTS / GAP. Reuse verification per component. Check real upgrades,
  mixed damage, dual damage, backup, failover, publication errors, guest
  power loss, formatting and the prepared, C and six durable controls.
  Distinguish application file bytes, synchronous latency and SQL time.

M40j COMPOSITION / HAVE for dual-copy publication, suffix bounds,
exact prefix checks, compatible read and backup, failure injection,
process and guest recovery. New builds can read both formats. Upgrade
both members before writing a suffix.

- M40k COMPOSITION / GAP. Measure overlapping the two independent
  replica directory syncs after data sync. Preserve both barriers and
  require independently targeted directory errors, a failed manifest
  write, power cuts and full cold checks. Measure sync worker creation.
- M40l EXISTS / GAP. First writes still clone shared tables and each
  append checks all prior rows. Investigate ownership of immutable row
  blocks and reliable mutation tracking across DDL, DML and rollback.
- M39ac2c, M40d2 and the physical NUMA and language gaps remain open.
  I18 records the separate hidden sort key issue.
- M39ab5c EXISTS / GAP. Measure the large-reply crossover in I19.
  Preserve fail-closed negotiation, transaction visibility and ACK.

#### M40k — Overlap replica directory syncs

- COMPOSITION / GAP. Preserve the existing complete data and catalog
  flush. Then open both replica directories in the drained group and
  reuse the existing scoped sync helper. Wait for both before staging
  CURRENT.next. Never overlap the rename or root sync. On descriptor
  exhaustion, flush the partial group and retry only the failed open.
  Keep serial fallback when a thread cannot be spawned.
- EXISTS / GAP. Use path-filtered strace EIO against each directory,
  manifest write and sync, rename and root sync. Check the actual
  path and operation, EOF, promotion and cold restart. Delay directory
  entries to prove overlap and verify manifest ordering in a real trace.
  Check descriptor and thread limits, both Docker placements, guest
  resets, six durable workloads and both prepared Clang controls.

##### M40k measured refinement — Reuse established names

The overlap-only trial left the directory window near 12 ms on the
single ext4 device. Reuse a successful directory barrier only within
the uninterrupted life of one elected writer, in the required private
directory. A default or refreshed snapshot has no such proof. The
first commit on a promoted or restarted writer must cover all names,
including any files left by a killed writer. Open existing inactive
slots without create, truncating the same file. On a missing name,
force both directory syncs before publishing. On any other open or
sync failure, retain the existing fail-stop behavior. Always sync
changed files, the staging manifest and the root after rename.
Verify first-use, warm reuse, recreation on one replica, cold startup,
an interrupted warm overwrite and an acknowledged warm overwrite.

M40k COMPOSITION / HAVE for concurrent first publication, conservative
restart and takeover, descriptor and helper fallback, creation and reuse
tests and new and existing slot power cuts. The measured speedup depends
on the workload, reader activity and filesystem.

- M40m COMPOSITION / GAP. Measure standby decoding and shared publication
  lock hold time on the same request stream. Compare a fresh load with
  reuse of validated unchanged data under the existing protection.
  Do not weaken checksum validation or promote an incomplete snapshot.
- M40l EXISTS / GAP. Identify the cost of snapshot copying by table.
  Compare shared row blocks with the hand-coded C preallocated rows,
  retaining SQL rollback, variable-length values and numeric fidelity.
- M39ac2c and M40d2 still require prepared worker profiling and bounded
  intermediate memory and deadlines. Physical multi-node qualification,
  host loss and the language gap registries remain open.

### M39ac2c. Prepared worker costs after numeric inlining

- EXISTS / PARTIAL. Use the same statements, frozen input and expected
  results as the optimized C replay. Compare before and after with both
  worker masks and both seeds. Keep compilation outside execution.
- COMPOSITION / GAP. Extend the isolated M39ac2 timing probe with
  per-table CPU, elapsed time, scheduler switches, insert publication,
  predicate, assignment, validation, undo and reply intervals. Compare
  matched scratch changes before retaining any optimization. Preserve
  version visibility, native residuals, intra-table order and errors.
- EXISTS / GAP. Verify the selected mechanism with a failing regression,
  both optimized references, the full rollback and recovery gates and
  the mapped and plain client protocols.

M39ac2c selection. DISTRICT shares the ORDER_LINE worker. Its 300
updates test 3,000 rows and the 100 reads scan another 1,000. The C
reference validates a dense key layout. Reuse native equality binding,
version-local grid and compact buckets instead. Measure the crossover
on two-column point queries with small inputs and both short and long
batches. Keep the existing 64-row floor for singleton probes, uniqueness
proofs and packed counts. Test candidate visits, misses, duplicate order,
residual comparisons, snapshots, append and rollback. No scheduling or
preparation boundary changes.

Use eight rows as the two-column floor. It is the first measured size
where four-statement savings exceed 1% on both placements. Two-row
probes did not consistently pay off even at 400 statements. A single
eight-row write can still pay extra cold-index cost. Keep all builds
lazy and timed. Verify both release ABIs and candidate counts.

M39ac2c verification and remaining gaps

- EXISTS / HAVE. Separate ORDER_LINE insert, staging, validation,
  reply and undo timings. Across both placements the slow worker also
  performed nine avoidable residuals per district update. Reused existing
  version checks and native predicate execution. No work moved to bind.
- COMPOSITION / HAVE. The small-table regression failed at 24 versus
  two visits. The change retained ordered duplicates, the live residual,
  misses and rollback. Tests on either side of both thresholds agreed
  with the previous release. Both reply transports and recovery passed.
- M39ac2d EXISTS / GAP. After the district improvement, profile the
  ORDERS index builds and residuals together with the 2,100-statement
  STOCK worker. Preserve timing boundaries and compare both CPU masks.
- I20 COMPOSITION / GAP. The standalone SQL shell treats an explicit
  BEGIN as PL/SQL. Verify snapshot commands independently of HA.
- M40d2 and physical dual-node validation remain open.

### I20. Start standalone transactions before PL/SQL dispatch

- EXISTS / GAP. Store already implements snapshots, rollback, savepoints,
  commit and deferred saves. The standalone run_sql_with path passes
  every BEGIN to the block parser, including a bare transaction start.
  A legacy directory can then persist unfinished DML at statement end.
- COMPOSITION / GAP. Share recognition of the three HA transaction start
  commands on complete lexer tokens. Preserve optional semicolons, case,
  whitespace and SQL comments. Reject nested starts without replacing a
  snapshot. Retire old savepoints at transaction entry. Keep real anonymous
  blocks in the native PL/SQL path. Leave HA writer admission, abort state,
  snapshot selection, transaction completion and publication unchanged.
- EXISTS / GAP. Verify actual CLI output, library snapshots, HA spelling
  parity, nested starts, ordinary PL/SQL, legacy directory close and
  reopen, process death and ordinary commit/rollback. Check both modes
  and the full failover and mapped reply gates. The legacy JSON path
  has no new host-crash guarantees.

I20 gate review

- EXISTS / HAVE. Complete starts, including commented and mixed-case
  forms, enter the existing snapshot machinery. PL/SQL retains its JIT.
  Nested starts preserve the active snapshot. SAVEPOINT and ROLLBACK
  TO work within it. The shell cannot rewind to a stale savepoint.
- COMPOSITION / HAVE. CLI, library and HA regressions went from four
  failures to four passes. Close and SIGKILL reopened only committed
  table data. Reconfirmed JIT entry with SQL and PL/SQL tracing.
- EXISTS / GAP beyond I20. Legacy JSON persistence still has no
  power-loss protocol. Use the HA store for replicated commits. The
  separate M40l shared-snapshot and M40d2 memory limits remain open.

### M39ac2d. Prepared ORDERS and STOCK

- EXISTS / PARTIAL. Recheck the two heavy four-worker groups after
  I20. Use the C latest and pending order lookups and direct stock
  updates as controls. Time index construction by key, first-row
  ordering checks, native candidate evaluation, setup, undo and cleanup.
- COMPOSITION / GAP. Use evidence to choose a reusable operation. Match
  SQL ordering, ties, rollback and index invalidation. Charge all live
  data access to execution. Preserve generated residuals and fallbacks.
- EXISTS / GAP. Require a live reproduction, a failing regression,
  matched probes, checked releases at both placements and the full
  transaction, shared reply, container and power-loss gates.

M39ac2d design after live trace. The 200 ordered reads submitted
22,036 or 22,018 positions to ordering checks and evaluated 2,920 or
3,029 native residuals. On CPUs 44–47 the ordering checks took 61 µs
per trace, excluding the three index builds. Retain successful numeric
monotonicity checks on the existing versioned index. The first source
position uniquely identifies a nonempty bucket inside one unchanged
index because each row has at most one key. Include the physical sort
column and direction. Never cache a winning row or predicate result.
Cache only groups at least as large as the single-key index floor and
bound the number of proofs per index. Release on eviction, replacement
of indexed keys, append, row replacement or edit of the sort column.
Retain through unrelated payload updates. Preserve ties and all checks
for NULL, wide integers, nonnumeric values, short or malformed rows,
alternate sort orders and full scans. Benchmark before retention.

M39ac2d review and remaining gaps

- EXISTS / HAVE. Counted ORDERS candidates, order checks, residuals,
  index builds by column and STOCK setup, mutation and binding cleanup
  on both seed traces. Kept data-dependent work inside execution.
- COMPOSITION / HAVE. Positive order proofs are bounded to 32 per
  versioned index. Passing tests cover ties, changing residuals, order
  direction and column, invalidation on membership and row changes,
  the size bound and rollback. The two release placements still differ.
- M39ac2e EXISTS / GAP. The STOCK worker now takes about as long as
  ORDERS, CUSTOMER and HISTORY together on CPUs 44–47. Trace schema-only
  work in UPDATE setup and per-row validation. Compare binding constraint
  metadata once with scanning it during every row mutation. Keep
  data-dependent keys, checks and errors live at execution and test
  mixed and constrained tables as well as the warehouse data.
- M40l, M40d2, full Oracle coverage and physical dual-node validation
  remain open. The volatile benchmark does not prove durable throughput.
- M39ac2f EXISTS / GAP. I21 needs separate cold and warm probes and
  repeated width-two streaming controls across binary layouts.

#### M39ab5c — Stream single-query results into private reply storage

- EXISTS / HAVE. Native direct projection already supports borrowed text,
  provisional count digits, SQL byte limits, stable order and prepared
  batch output. Single SELECT still calls select_rows before formatting.
  The 1,024-row text cost probe reports 131,904 allocations for 64
  executions. Reuse the direct reply target without exposing unfinished
  bytes to shared-memory clients.
- COMPOSITION / GAP. Bind once per invocation. Keep typed callers on
  owned rows and preserve the common general query path. For a standalone
  String remove unused count digits only when the match count shrinks
  across a decimal boundary. Test exact and short budgets, early abort,
  zero rows, order, NULL, UTF-8, COUNT, typed consumption and fallback.
- COMPOSITION / GAP. Compare both releases with the real ordinary and
  shared clients, full-byte verification and alternating placement. Check
  allocation counts, the prepared warehouse control against Clang,
  existing limits, transaction rollback, publication and restart tests.
  Preserve the final authorized copy into the session mapping.

M39ab5c COMPOSITION / HAVE. Verified direct single-query streaming,
bounded visible count correction and errors, full delivery over both
transports, SIGKILL and guest reset recovery. Reversed connection order
for I19. Both new sessions showed median zero minor faults on the
largest fixture. The old second session had 630–715 faults per request.
- M39ab5d COMPOSITION / GAP. Measure repeated standalone buffer reuse
  across HA requests without exposing unfinished output or retaining
  unbounded session capacity. Keep ACK and publish ordering intact.
  Continue the independent I21 controls and M39ac2e STOCK work.

#### M39ac2e — Bind write constraints by table

- EXISTS / HAVE. The order-preserving batch groups table-local statements
  under an exclusive store borrow. DDL is outside the accepted batch.
  Unique key locations, required slots and CHECK column locations are
  stable for this lifetime. Standalone DML binds against the current table.
- COMPOSITION / GAP. Build one shared schema description per written
  table in worker order. Use the existing group boundary to advance
  metadata. Keep read-only groups aligned without scanning their columns.
  Reuse the same validation code in standalone writes and prepared
  INSERT and UPDATE. Check required slots in schema order and evaluate
  the last assignment to a repeated slot against the original row.
- EXISTS / GAP. Keep candidate values, live unique proofs, key-changing
  assignments, earlier staged changes, CHECK results, foreign references
  and error order dynamic. No borrowed row survives mutation. Preserve
  rollback, malformed-row guards, statement order and NUMA gates.
- COMPOSITION / GAP. Count key binding across mixed insert and update
  groups and read-only boundaries. Compare constraint failures with the
  old release. Check 1, 2 and 4 workers and both Clang modes on two
  inputs and CPU placements, separate preparation, count allocations
  and syscalls, and repeat durability and mapped reply checks.
- M39ac2e extension COMPOSITION / GAP. The same validator is used
  inside INSERT SELECT, UPDATE FROM, MERGE and multitable INSERT.
  Avoid rebuilding its new vectors for each row. Bind one description
  per destination with the existing staged rows and test late failure.

M39ac2e COMPOSITION / HAVE. All three execution-time schema walks
disappeared on STOCK. Shared validation and live key, NULL, CHECK,
foreign key, multi-table rollback and restart tests passed.
- M39ac2g EXISTS / GAP. Compare native mutation dispatch and publication
  costs against the three direct C field writes. Inspect generation
  boundaries, version detach, undo and buffer ownership. Require live
  predicates and atomic staging, including mixed cell and row writes.
- I22 EXISTS / GAP. Fix target binding for MERGE. The current parser
  rejects target qualification and silently ignores unknown columns.

#### I22 — Resolve MERGE target columns before scanning source rows

- EXISTS / GAP. The [Oracle MERGE example](https://docs.oracle.com/en/database/oracle/oracle-database/26/sqlrf/MERGE.html)
  qualifies assignment targets with the destination alias. The current
  parser takes a single identifier and the executor ignores unknown
  names. Reuse the identifier and column-reference readers, keep
  qualified column tokens separate and verify the destination owner.
- COMPOSITION / GAP. Bind update and explicit insert slots once before
  the source loop. Reject invalid columns with ORA-00904 even on an
  empty source. Keep old-row expression semantics, column order, mixed
  assignments and existing validation and atomic publication.
- Verify the native SQL and PL/SQL entries, table and alias owners,
  invalid owners and unknown slots, empty sources and late constraints.
  Compare valid unqualified statements with 71e22a2. Recheck release,
  client rollback and warehouse controls.

I22 review and remaining gaps

- EXISTS / HAVE. Destination qualifiers are checked at parse time.
  Slot lookup runs once for each assignment or named insert column.
  Existing write validation, expression compilation and statement
  staging are retained.
- COMPOSITION / HAVE. Native CLI, PL/SQL, stored cells, empty input,
  malformed assignment, failed HA commit, rollback and a process kill
  after a second uncommitted MERGE exercise both destination lists.
- I23 EXISTS / GAP. Preserve a quoted column as one identifier through
  SQL reads. Check direct and wildcard projections against a conflicting
  suffix, including a qualified expression and join. Do not change the
  stored representation or introduce interpreted evaluation.

#### I23 — Bind quoted read columns without losing their delimiters

- EXISTS / PARTIAL. The lexer already unescapes doubled quotes and
  returns a complete UTF-8 token. It also separates the qualifier dot
  from the leaf token. Keep the SQL delimiters on the column in
  Expr::Col through prepared template keys and both native compilers.
  Do not reinterpret quoted NULL, NEXTVAL or * as SQL syntax.
- COMPOSITION / GAP. Use one reader for a delimited column and owner.
  Reuse RowCtx::slot and the original schema when binding projections,
  predicates and arithmetic. Preserve generated wildcard column names
  and join dependencies. Keep unquoted binding allocation-free.
- Verify the two previously failing live queries with an adjacent V,
  keyword and UTF-8 names, a literal wildcard, equality and USING
  joins. Confirm direct and general projections, prepared SQL, committed
  output through mapped clients and a cold restart.
- I23 COMPOSITION / GAP. Projecting d."cost.v" and p."cost.v"
  from distinct aliased tables produced 10 twice, and d.* raised
  ORA-00904. Bind the projection after FROM during parsing. Keep each
  query's alias list local. Do no name rewriting during row execution.

I23 review and remaining gaps

- EXISTS / HAVE. One column reference reader now separates quoted
  leaves from table prefixes throughout projection and native binding.
  Wildcards preserve literal dots, case and embedded quotes. The
  preparation-only projection pass resolves local FROM aliases.
- COMPOSITION / HAVE. CLI, strict executable queries, qualified JOIN,
  USING, wildcard projection, native arithmetic, the socket and a sealed
  mapped slot all returned the expected values. A forced restart
  excluded the uncommitted row and preserved the previous mapped bytes.
- I24 EXISTS / GAP. Complete identifier handling beyond these column
  reads. Catalog and mutation lookups still use case-insensitive
  matching. Preserve quote information through DDL and DML and verify
  case-distinct names, quoted owners and self-join range variables.
- M39ac2g and M40l remain open. Keep testing in-place clients and
  isolate the remaining cost of final publication without exposing
  speculative data.

#### M39ac2g — Publish staged updates in the partition undo buffer

- EXISTS / PARTIAL. Clang changes the three STOCK fields in place.
  SQL must first evaluate every assignment from the old image and
  verify the statement. Each replay currently copies 3,000 records
  (120,000 bytes) from staging into undo and grows that log 11 times.
  Reuse the existing Replacement swaps and scoped partition ownership.
- COMPOSITION / GAP. The worker has one group for each table in the
  same order as its partition. Bind its local table slot at preparation.
  Set aside at most a bounded number of records using the assignment
  count as a point-update estimate. Keep larger ranges dynamically
  growable. Stage in that table's own vector. Track how many records
  were swapped and ignore any unvalidated tail on error or unwind.
  Reverse swapped cells and rows before truncating appends. Preserve
  Weak token expiry, copy-on-write snapshots and lookup invalidation.
- Check growth on 64, 256 and 1,024 prepared point updates, faults
  during staging, mismatched worker and catalog order, repeated and
  mixed writes and late constraint rejection. Compare the old and
  new public releases against both C modes and both frozen seeds.
  Distinguish execution from preparation and measure the worker groups.
  Repeat the resident, shared client, durability and NUMA gates.
- M39ac2g COMPOSITION / HAVE. The new point-update controls pass with
  zero growth. Slot binding, the applied prefix and rollback pass the
  reordered mixed-batch case. Preserve snapshot and key checks in the
  next comparison.
- M39ac2h EXISTS / GAP. Recheck the critical worker after direct staging.
  Separate STOCK mutation and index token maintenance from worker
  teardown and ORDER_LINE and ORDERS work. Retain the same C controls.
- I25 EXISTS / GAP. Validate every named UPDATE and INSERT destination
  before publication. Reuse MERGE column binding and check HA restart.
- I26 EXISTS / GAP. Isolate derived table names from the resident
  catalog. Check successful, failed and nested queries, plus a write
  in the same durable transaction.

#### I26 — Query-local materialization

- EXISTS / HAVE. Reuse Store::memory and the shallow Arc table snapshot
  already used by Transaction::new. Reuse Db::table, add_table and
  select_rows. Direct queries already decline derived inputs.
- COMPOSITION / GAP. Build a local catalog only for derived inputs or
  a referenced view. Keep the outer Store, lookup tokens, transaction
  and catalog unchanged. Materialize each SELECT in definition order.
  Within the local catalog replace only the matching binding, including
  a synonym. Consult views after explicit definitions. WITH inputs must
  precede dependent inline views. A failed query must drop all temporaries.
- Check the same live SQL and durable fixtures before and after. Require
  the original balance and a committed audit row after SIGKILL, exact
  inline, synonym, view and chained results, and no table loss when
  a subsequent definition fails. Verify native dispatch and the ordinary
  direct path. Review callers and callees after committing.
- I26 COMPOSITION / HAVE. Four failing cases now pass including the
  transaction recovery test. The query-local snapshot protects every
  return path. The prior table versions remain shared.
- EXISTS / GAP. Derived metadata still infers a common type from the
  first field. Full column typing and recursive SQL remain outside I26.

#### I25 — Bind named write destinations

- EXISTS / HAVE. Reuse col_index, MERGE destination checks, native
  mutation frames, prepared worker binding, WriteRules and existing
  statement-level staging. Keep the prepared execution interval free
  of per-row destination lookups.
- COMPOSITION / GAP. Fail UPDATE binding on an unknown name, even for
  a miss. Bind UPDATE FROM before scanning. Bind INSERT columns once
  for VALUES, RETURNING and SELECT and for every ALL or FIRST branch.
  Keep one destination journal per real table and address its slots
  by branch. Validate before running the source or publishing peers.
- Verify empty inputs, valid reordered columns, mixed valid and invalid
  assignments, untaken branches, embedded PL/SQL, strict and ordinary
  batch preparation, generation stability and crash recovery. Repeat
  the prepared C comparison and allocation controls on both fixtures.
- I25 COMPOSITION / HAVE. Both binders reject invalid destinations.
  Verified peer rollback, empty sources, reordered columns, default
  values, synonym constraints, restart and both replay controls.
- EXISTS / GAP. Column arity validation, case-sensitive DML identifiers
  and the other I24 grammar cases require separate coverage.

#### M39ab5c — Reproducible receive-byte checks on the warehouse trace

- EXISTS / HAVE. The real CLI negotiates a sealed read-only slot and
  writes the mapped payload directly. The durable.sh harness already
  drives a full batch, checks every byte, kills only its own process
  and verifies the nine recovered tables against the replay export.
- COMPOSITION / GAP. The existing durable check accepted an unknown
  option without exercising shared memory. Add an explicit opt-in check
  that traces only batch clients with stdout redirected to regular
  files. Use the same owned disposable database for writes and restart.
  Compare the read-only batch over both transports after the kill.
  Verify one descriptor, one read-only mapping and header-only socket
  receipt for each large mapped batch. Separate the one-byte handshake.
- Require exact CLI output in every case. Check the ordinary socket
  payload plus the eight-byte header and account separately for the
  CLI newline. Check rejection of a missing mapping, unexpected body,
  incomplete output and misspelled options. Retain the old plain mode
  without a new runtime dependency. Run both frozen seeds.
- M39ab5c COMPOSITION / HAVE. Both frozen traces, the ordinary path,
  missing events, forced fallback, truncation and argument checks pass.
- M39ab5 EXISTS / PARTIAL. A trusted client reads the slot in place.
  The server copy and accounting for mappings retained after client
  disconnect remain open. Preserve publication isolation.

#### M39ac2h — Group prepared UPDATE assignments by worker

- EXISTS / HAVE. Each worker exclusively owns its Bindings, grouped
  tables and emitted code. The old binder creates a vector for each
  SET list. Observed 1,000 releases of three-column lists in STOCK,
  624,000 bytes of capacity. The C worker consumes a contiguous array.
- COMPOSITION / HAVE. Reserve the total number of assignment slots in
  one worker-owned vector. Bind the original expressions and retain
  an index range per update. Lend only that range to the statement
  for preparation and native execution. Reuse the same binder for
  standalone UPDATE with its own local buffer. Derive each group's
  undo estimate from its bound slots. Keep literal storage, typed
  exits, publication, invalidation and undo semantics unchanged.
- Require bounded execution frees at all point sizes. Test changing
  widths, reordered groups, text, spilled arguments, misses, failure
  and rollback. Count worker destruction inside the measured interval.
  Compare freshly prepared releases against both optimized C paths,
  include both seeds and placements, and recheck durability and clients.
- HAVE. Both traces, both binding modes, 1–3 worker semantic checks,
  1/2/4 worker performance comparisons, clean and failed publication,
  container loss and guest reset passed. No change to mapped slot
  ownership. Release counts and request timings are recorded in
  [the benchmark](oracle-rust-benchmarks.md#worker-storage-for-prepared-update-2026-12-27).
- M39ac2i EXISTS / GAP. Indexed C still leads by 1.50× on CPUs
  44–47. Separate worker cleanup, per-row native evaluation and
  dispatch from table lookup and publication. Recheck the one-worker
  results before assuming the vector change benefits every placement.
  Keep I27 and real multi-socket measurements open.
- M39ac2i follow-up. The 160-pair repeat reproduced a −1.48% median
  regression (I28). Test release at last use within the worker buffer
  and compare to both controls on the same frozen traces. Require
  the result, rollback, memory and recovery gates before adoption.
- M39ac2i COMPOSITION / PARTIAL. Verified the early release alternative
  with 192 paired executions. It lost at both worker counts. Rejected.
  EXISTS / GAP. Count shared template releases, argument storage and
  lookup costs for the single worker before changing ownership again.

#### M39ac2j — Reduce the size of each bound expression

- EXISTS / HAVE. The numeric kernel owns its variable order and private
  input frame. Shared templates retain a OnceLock for their typed code.
  Lowering clones operands into owned machine-code closures. The only
  external input rewrites are window and PRIOR bindings before evaluation.
- COMPOSITION / HAVE. Local bindings currently reserve both IR and its
  compiled replacement. Use mutually exclusive states. Drop local IR
  only after publication succeeds. Preserve lazy numeric evaluation,
  strict typed preparation, repeat preparation and typed-to-numeric
  transitions. No extra per-site allocation. Keep shared cache semantics.
- Require a SET operand including its column to fit within the byte
  budget of three 64-byte cache lines on x86-64. Test both preparation
  orders, text, wide numbers, NULL and retained native operands.
  Rerun cold and warmed controls, both seeds, old and grouped layouts,
  optimized C, publication, shared client and recovery checks.
- M39ac2k EXISTS / HAVE for measurement. Two 24-pair warmed controls at 1,024 rows
  showed a 5–6% slowdown in reused projection. The new release's
  with_inputs disassembly tests the shared tag, jumps to another
  comparison of the same tag, then reaches the numeric entry. Test
  dispatching once and binding only in the local branch. Retain strict
  preparation and both ABIs. Judge the change on balanced row and mixed
  controls, including complete execution and cleanup.
- M39ac2j EXISTS / HAVE. Compact width reached 168 bytes, with 8.3–8.4%
  fewer allocation bytes during binding. Both ABIs passed. Replays
  checked every output, generation and final table. I16, I27 and I28
  remain open. Physical multi-node behavior remains unverified.
- M39ac2l COMPOSITION / HAVE. ORDER_LINE previously accounted for about 0.3 ms
  of first-use index construction. Compare the C first_line operation
  to a run-aware index builder without assuming a fixed line count or
  moving initial index work outside timed execution.
- M39ac2k COMPOSITION / HAVE for evaluation. Inspecting the release
  assembly verified one dispatch. The release lost 0.64% in the mixed
  replay and failed to recover reused projection in either order.
  Reject the implementation. I16 and I28 remain open. Check numeric
  kernel call overhead separately from the typed path.
- M40 EXISTS / GAP. In the B diagnostic, serial manifest and root
  syncs together occupied about 5.2 seconds per 400 commits. Keep
  publication ordering, crash coverage and all existing barriers.
  Resolve the I27 variation on a slow run before changing scheduling.

### M39ac2l — adjacent equality groups, 2026-12-28

Use C first_line as the comparison. Verify adjacency on the current rows. Never bake in five lines, sort input or assume dense keys. After the direct proof, try a checked [start,end) directory for repeated pairs on dense grids. Reuse the gathered coordinate array, bound the directory by grid area and reject a second run for a slot. Preserve the stable scatter path for split groups and wide tables. Send bounds through the existing position iterator to native projection, mutation, order proofs and general scans. No row-number scratch or per-probe allocation. Keep index creation inside execute.

- COMPOSITION / HAVE. Grid validation, stable grouped fallback, append promotion, version tokens, residual and shared reply checks.
- NEW / HAVE. Test uneven groups, negative keys, holes, nonzero start, split runs, total versus remaining, key edits, append and rollback. Require bounds in place of per-row vectors.
- COMPOSITION / HAVE. Compare cost, two verified prepared traces, matched Clang and SQL, warmed probes, shared clients, durable commits and recovery on each layout. Retain only with measured benefit.

#### Projection control for M39ac2l

- COMPOSITION / HAVE. Inspect release Frame::candidate and compare the current three shapes with a cursor that resolves the full scan and consecutive hits into an absolute range on entry. Keep the initial count independent of cursor progress. Use the same scratch build for each alternative and stop if the measurement fails to support a change.

#### Gap Registry after M39ac2l

- NEW / HAVE. Consecutive runs, source-order fallback, version changes
  and relative totals verified. The two prepared traces saved 88,008
  execution bytes apiece. The isolated index build won 142/144 pairs.
- COMPOSITION / HAVE. Prepared, Clang, client, transaction, placement
  and crash controls completed. The alternative 32-byte cursor lost
  36/36 first-use and 36/36 reused projection comparisons. Reject it.
- M39ac2m COMPOSITION / GAP. I16 persists. Separate output formatting
  and row context setup from candidate iteration with identical full
  scans. Profile numeric and borrowed text columns together. Recheck
  the worker and indexed C controls before accepting another layout.
- M40 EXISTS / GAP. I27 recurred with the last B/4 case at 38.62
  requests/s. Capture publication timings on a slow run. Physical
  multi-node placement and host-loss resilience remain open.

### M39ac2m — resolve numeric inputs once, 2026-12-28

The C reference indexes cells by position. Numeric SQL keeps the compiled
variable names even after schema binding. Count name classifications
during actual prepared execution and separate rejected, numeric, text
and mixed projection costs. Keep preparation outside the timer and
verify byte-identical output in each case.

- COMPOSITION / HAVE. RowCtx::slot, the numeric emitter, typed exit,
  per-worker template cache and argument frame already exist.
- COMPOSITION / HAVE. Bind row numbers distinctly from absent columns.
  Preserve dynamic row numbers, local unbound evaluation, binding by
  schema, missing values, narrow and wide numeric conversion and the
  typed path. A cached native program must never retain table slots.
- COMPOSITION / HAVE. Compare reordered full scans and two frozen
  prepared traces to 2bb9a40, prior controls and optimized Clang.
  Verify allocation, client and failure checks before shipping.

#### Gap Registry after M39ac2m

- COMPOSITION / HAVE. Counted zero name checks and 13,360/13,372 bound
  reads inside the two prepared traces. All 243 tests in both profiles,
  reordered release, Clang, clients, cold recovery and reset gates passed.
- M39ac2n COMPOSITION / GAP. I16 varies between the standard driver
  and the projection matrix even under all relative executable orders.
  Vary prior statement order inside the same executable. Check numeric
  input, conversion and mixed text output before extending the fast path.
- M40 EXISTS / GAP. No fsync trace yet reproduced the B slowdown.
  Use in-process stage timing on the independent durable workload.
  Keep all publication barriers and transactional visibility unchanged.
  Physical dual-node placement and host-loss resilience remain open.

### M40n — independent transaction publication, 2026-12-28

- EXISTS / HAVE. Reuse the frozen independent requests, dependency
  ordering, exact replies, old-snapshot reads, standby verification and
  cold restart. A slow write delays later admissions. Do not add waits
  together when their intervals overlap.
- COMPOSITION / GAP. Measure queue delay, work before publication,
  exclusive lock delay, encoding and staging, file sync groups, temporary
  manifest and final rename plus root sync separately. Check the full
  commit count and generations. Use release and diagnostic timing for
  different purposes.
- COMPOSITION / GAP. Use the measured dominant stages to choose a
  change. Require fail-closed publication, crash-before-rename recovery,
  acknowledged durability, two replica barriers, fresh and reused file
  coverage, descriptor pressure and the same verified workload.

#### M40n design after stage measurements

Across the first slow B/4 run the writer spent 8.10 s syncing replicas,
4.05 s staging and syncing CURRENT.next, and 3.84 s renaming and
syncing the root in 19.25 s. Each of the last three operations is
necessary. The final file sync group and a *new private* temporary
manifest can run together if both replica directory entries are already
durable. CURRENT alone decides visibility. Rename only after all syncs
succeed. Keep the root barrier before acknowledgement. Never speculate
on the first write after election, creation of any slot, or an existing
temporary file. Retain the ordered path in those cases.

- COMPOSITION / GAP. Flush each full group of ten before the next data
  open. Include at most one extra descriptor and one extra sync helper
  for the private manifest. Reuse open_with_flush and sync_files,
  including exhaustion, join and error propagation.
- COMPOSITION / GAP. Trace overlap on a full group and both completions
  before rename. Inject replica EIO with a staged manifest and verify
  unchanged CURRENT, promotion, stale temporary recovery and cold start.
  Check reused names under the small descriptor budget.

M40n COMPOSITION / HAVE for measured stage attribution, overlap of the
final established group, low descriptor behavior and fail-closed
publication. Live fault, standby, cold restart and guest power-loss
checks passed. No change to snapshot visibility or the disk format.

- I27 PARTIAL. Measure underlying device and filesystem variance on
  deployment hardware. Preserve isolation and the final directory sync.
- Production qualification GAP. A two-node guest verifies placement
  and recovery logic. Independent physical NUMA nodes, loss of a host
  and storage isolation need separate qualification.

#### M39ab5e — Scoped in-place access from a Rust client

- EXISTS / HAVE. Reuse the @shm 1 handshake, memfd seals and read-only
  mapping, bounded mapped length, single outstanding request and ACK.
  Existing CLI customers keep the raw stdout path and ordinary sockets.
- COMPOSITION / GAP. Offer a persistent connection for applications
  with one consumer callback per line or batch. Process a mapped byte
  slice directly, reusing the same address after the callback. Read
  inline replies into reusable, caller-bounded storage. Preserve SQL
  errors as wire bytes. Reject line framing injection before writes.
- COMPOSITION / GAP. A read-only mapping does not freeze the server.
  Require an explicit unsafe trust boundary for the private peer.
  The server must never change the bytes while a callback runs, even
  on timeout. Borrowed bytes cannot escape the callback. Write the ACK
  only on normal return. On a panic, I/O error or bad frame, disconnect
  and refuse reuse. No speculative output or automatic write retry.
- COMPOSITION / GAP. Validate inline, mapped, oversized and batch
  responses, pointer reuse, absent ACK on panic, truncated frames,
  recovery and compile-time lifetime rejection. Measure all payload
  bytes against a reused ordinary socket client on identical SQL.

Test entry points are ha::shared::client::tests and the failover
replies module. Confirm the public borrow contract using rustdoc and
compile the usage example against the actual release library. The
ignored comparison rotates two warm sessions, checks complete UTF-8
results and times query receipt through consumption and ACK.

#### Gap Registry after M39ab5e

- COMPOSITION / HAVE. Scoped borrowed replies for trusted local Rust
  clients, bounded fallback, ACK and disconnect handling. Measured
  96 of 96 wins for large replies with byte-for-byte validation.
- COMPOSITION / PARTIAL. The producer copies only finalized output.
  Direct generation would expose rejected transaction bytes to an
  already connected reader. Require private staging until publication.
- NEW / GAP. Qualify untrusted clients and a process-wide budget for
  mappings retained beyond disconnect. Memory bandwidth, placement
  across physical NUMA nodes and device variability remain open.

### M39ac2o — Native mutation loop, 2026-12-28

- EXISTS / HAVE. Clang reference.c processes a candidate in one pass.
  SQL emits separate next, filter and action calls. Check real invocations
  in an isolated instrumented build on both frozen traces. Compare to
  the exact candidate count, with one invocation for an empty input.
- COMPOSITION / GAP. Reuse store::Positions and the direct projection
  loop pattern. Keep the mutation kind fixed by code generation, use a
  single typed leaf per candidate and the generated back edge. Preserve
  original SET inputs, late constraint failures, rollback, row order,
  and status counts. Verify no extra EOF call and no tree execution.
- COMPOSITION / GAP. Test empty, point, filtered and multirow operations,
  late failures, prepared and ordinary paths. Compare the full prepared
  execution interval, allocation counters, both optimized Clang modes
  and current release. Retain I16 as a separate projection issue.

#### M39ac2n control alongside M39ac2o

- EXISTS / HAVE. The earlier I16 test used different executables
  for the mixed workload and the projection alone.
- COMPOSITION / GAP. Keep one executable per release library and
  vary the prefix by a runtime argument. At 1,024 rows run no prefix,
  reads only, lookups plus prepared writes, both or the standard
  sequence including smaller fixtures. Use the unchanged prepared
  projection and update oracles. Rotate all three library versions
  on CPUs 2 and 44. Separate this from the matched warehouse rates.

#### Gap Registry after M39ac2o

- COMPOSITION / HAVE. Fused native mutation loops preserve the actual
  write and rollback results. Confirmed 8,000 fewer native entries per
  trace and lower paired times on prepared point, mixed and full writes.
- EXISTS / PARTIAL. Indexed C retains a lead on every warehouse cell.
  Timing differences between copies of the prior binary exceed the
  overall paired change. Keep the verified row gains and report no
  established warehouse gain. Recheck the rejected-row scan.
- M39ac2p COMPOSITION / GAP. Release disassembly for a payload change
  shows a locked decrement when removing the local weak index token,
  a locked compare-exchange in Arc::make_mut, and another when
  refreshing that token. Measure actual counts and time by worker
  before changing ownership. Compare an exclusively owned table group
  with the original version checks. Verify external weak observers,
  savepoints, copy-on-write, key changes, stale proofs, failure and
  recovery. No weakening of publication ordering.
- M39ac2n COMPOSITION / HAVE for the prefix comparison. First
  projection faults change with prior lookups. Reuse eliminated those
  faults. I16 remains PARTIAL for linked-driver sensitivity. Check
  generated projection and formatting layout independently of DML.

### M39ac2p — Worker index ownership

1. Trace detach, refresh, copy-on-write and elapsed replacement time
   per worker in a diagnostic copy on both frozen seeds. Compare C's
   retained STOCK positions against the repeated SQL version checks.
2. Test index lifetime, external readers, changed keys, append and
   rollback through actual workers before specializing the cache.
   Preserve the guarded path for general database access.
3. Check token counts independently of timed release builds. Rotate
   both prepared releases, indexed Clang and scan Clang. Validate all
   replies and final rows, failed batches and durable recovery.

#### Measured design and gap registry

- EXISTS / HAVE. Both 600-request traces detach and reattach 1,900
  tokens, including 1,000 on the STOCK lane. After detach, 1,800
  replacements had no other strong or weak observer. The diagnostic
  measured 61–64 µs in STOCK replacement including the timer.
- COMPOSITION / GAP. Use the strict binder's table-local proof and
  existing write-rule queue to scope indexes to each writable group.
  Begin with an empty directory, invalidate affected keys and ordered
  or packed proofs as before, extend valid indexes on append. Discard
  scoped indexes on transition or exit, including failure. General
  workers and read-only groups retain versioned tokens. Keep every
  Arc::make_mut to honor snapshots and outside weak references.
- COMPOSITION / GAP. Test zero worker token creation on actual indexed
  hits, one and two workers, ordering, key moves, insertions, independent
  table groups, abort, external Weak invalidation and rollback to savepoint.

#### Production coverage after M39ac2p

- COMPOSITION / PARTIAL. HA transaction.rs still uses Batch::prepare.
  Its generic statements keep version checks. Prove eligibility per
  genuinely bound group in this caller before extending the optimization.
  Do not change supported SQL, automatically retry writes or reject an
  otherwise accepted batch to gain eligibility. Require mixed native and
  generic groups, array ordering, rollback and a killed-server replay.

#### Gap Registry after M39ac2p

- COMPOSITION / HAVE. Scoped index lifetime, external readers, undo,
  append, two-table ordering, paired release and recovery controls.
  Eliminated 1,900 drop and refresh pairs per trace. Isolated STOCK
  won 64 of 64 pairs. No proven whole-workload throughput improvement.
- EXISTS / PARTIAL. Recheck HISTORY (append only), I16 formatting,
  worker cleanup and the remaining gap to indexed Clang. Confirm the
  production binder's eligibility separately as described above.
- M39ac2q COMPOSITION / GAP. In 48 diagnostic processes the second
  grid coordinate was constant for STOCK, ORDERS by district and
  DISTRICT. Reuse gathered exact primary keys for a dense ordered
  run or grouped positions. Share Buckets::grouped and keep sparse,
  invalid and mixed numeric fallbacks. Test duplicate positions,
  signed zero, nonconstant appends, payload and key updates, rollback
  and memory caps. Measure the complete build and prepared workload.

### M39ac2q — Reuse gathered keys for a constant second coordinate

1. EXISTS / HAVE. Confirmed the fallback on the measured release's
   diagnostic build and verified 96-row live mutation, nonconstant
   append and explicit rollback. C validates dense layouts once,
   then looks up STOCK and DISTRICT by their first coordinate.
2. COMPOSITION / GAP. Test the grid builder with a constant second key
   before coding. Use the same compact primary builder for table-backed
   and gathered integer keys. Preserve direct and grouped formats,
   exact conversion, order, sparse cutoff and checked arithmetic.
   Represent a primary-only result without grid metadata. Unsupported
   coordinates retain the existing full primary fallback. Never infer
   a match from one key alone. Check appends, key and payload edits,
   snapshot restore, signed bounds, malformed and shuffled values.
3. COMPOSITION / GAP. Alternate before and after diagnostics on the
   frozen seeds, timing the entire build including any fallback. Check
   all replies, typed reads and final data. Keep diagnostic timing
   separate from full release comparison, row costs, grouped workloads,
   hardware placement and recovery checks. Review HISTORY and I16.

#### Gap Registry after M39ac2q

- COMPOSITION / HAVE. Reuse the exact primary coordinates and existing
  bucket types. Confirmed three avoided rescans, the full set of
  residual, append, rollback and durability checks, and 153 wins in
  180 SQL pairs. Retain for the repeated whole-workload and constant
  build improvements. The indexed C lead remains.
- M39ac2r COMPOSITION / GAP. I29. Compare a separate primary-only
  construction exit with the shared branch, using both code orders
  and the same checked row allocations. Keep the old two-dimensional
  allocation bound and order proofs. Verify append-only HISTORY, I16,
  four-worker variation and the full warehouse workload.
- EXISTS / PARTIAL. I11 and I18 share a source-key binding defect on
  this release. Cover order keys outside the visible columns in native
  plans and general projection without exposing extra result columns.
  HA group eligibility, production resource bounds and qualification
  on physical multi-socket hardware remain open.

### M39ac2r — First-build cost for two-key grids

- EXISTS / HAVE. Confirm live cardinalities and assembly. The first
  gather checks every numeric pair and computes the exact rectangle.
  The two scatter loops repeat two sign and two upper-bound checks per
  input. C validates its dense layout before calculating row offsets.
- COMPOSITION / GAP. Count calls to the probe validator in tests.
  Exercise complete, shuffled, split and adjacent keys, both signed
  extremes, empty cells and out-of-range probes that would otherwise
  alias another row. Verify the expected failure before changing code.
- COMPOSITION / GAP. Compare separating the constant-key exit and
  using only proven coordinates during direct, run and grouped builds.
  Keep independent checks for every probe and the checked rectangle,
  primary span, numeric conversion and memory limits. No unchecked
  indexing. Compare both function orders using the same typed rows.
- COMPOSITION / GAP. Run fresh builds, ordered SQL, scoped and general
  batch changes, recovery and full matched Clang and prepared SQL
  tests on both traces. Retain a measured improvement only after
  inspecting regressions, HISTORY, I16 and binary-to-binary variation.

#### Gap Registry after M39ac2r

- EXISTS / HAVE. The direct build failed the new probe-count check
  before implementation. Gathered pairs now use their proven rectangle
  during direct, run and scatter construction. Constant primary buckets,
  external probes and live residual checks retain their own limits.
- COMPOSITION / HAVE. Two code orders, fresh construction, 200 CLI
  tables, both prepared traces, Clang controls and identical executables
  verified. I29 is closed for repeated builds. The first ORDER_LINE
  build remains flat and the warehouse-wide change is inconclusive.
- EXISTS / PARTIAL. Optimizing for prepared groups leaves the general
  HA batch on its versioned path. Keep the existing mapped client for
  large local replies and the ordinary socket for small ones.
- COMPOSITION / GAP. Investigate the cross-cache four-worker spread,
  the largest first build, the HISTORY append difference and I16.
  Bind unprojected ORDER BY source keys under I11/I18 with the same
  validation as projected keys. Physical multi-socket testing, resource
  bounds and production qualification remain open.

### M39ac2s — Sort by source columns absent from SELECT

- EXISTS / HAVE. Reproduced I11 and I18 in the live release. A projected
  sort key works. Both binders reject the same key when omitted.
  The parser also strips table qualifiers before binding.
- COMPOSITION / GAP. Preserve column identity in ORDER BY. Resolve
  one-based ordinals and aliases against visible columns, then bind
  source names against the correct owner. Keep compound results scoped
  to output labels. Reject bad qualifiers, ambiguous sources, invalid
  positions, new DISTINCT keys and ungrouped source keys.
- COMPOSITION / GAP. Store physical sort offsets in the resident plan.
  The existing native position sorter, first-hit proof and reply loop
  must use separate sort and projection offsets. Include unfiltered
  ordered reads. Check edits invalidate proofs and hidden keys do not
  use output width or reply bytes.
- COMPOSITION / GAP. For the general and window pipelines retain needed
  source columns across join pruning and build each missing projection
  once. Share sort and fetch lowering. Remove internal keys after
  OFFSET, FETCH and ties and before returning typed or formatted results.
- COMPOSITION / GAP. Test first against the release and automate the
  regressions. Verify all SQL result paths, current warehouse traces,
  Clang comparison, mapped replies, transaction rollback and crash gates.

#### M39ac2s scope checks

- COMPOSITION / GAP. Live SQL and two failing tests showed a trailing
  compound ORDER BY could expose the right input's hidden keys. A
  literal text key was also mistaken for a column. Keep parenthesized
  sorts local, bind trailing keys only against the combined labels,
  share offset and tie handling, and exclude constant text from
  source binding. Check both SQL and procedural statement substitution.
- COMPOSITION / GAP. A live result exposed different NULL handling
  between ordering and FETCH WITH TIES. Share the comparison so the
  string 'NULL' cannot extend a group of missing values or vice versa.

#### Gap Registry after M39ac2s

- EXISTS / HAVE. Retain identifier spelling and visible width.
  Alias and ordinal resolution, ambiguous input errors, quoted numeric
  names and set scope verified. I11 and I18 are resolved for columns.
- COMPOSITION / HAVE. Bind resident keys as physical positions and
  general keys as temporary columns. Share comparison across sorting
  and fetch. Direct, grouped, window, join and compound tests passed.
- EXISTS / PARTIAL. Arbitrary unselected expressions and window frames
  remain under I6. The initial Compound field change broke durable
  catalog decoding under I31. See M39ac2s1 for the correction.
- COMPOSITION / GAP. Fix explicit cursor declaration order under I30.
  Keep I16 open for projection timing, including the ordered scan
  control. Address resource budgets, remaining PL/SQL features and
  physical multi-socket qualification before production sign-off.

### M39ac2s1 — Durable statement compatibility

- EXISTS / HAVE. Reproduced failure with the previously measured
  release and inspected the stored OR01 catalog, storage decoder, Db,
  AST, PL/SQL substitution, scope materialization and set lowering.
- COMPOSITION / GAP. Use the 123-byte original catalog as a regression
  fixture. Confirm decode fails, then require byte-identical re-encoding.
  Preserve the original Compound layout and all existing enum tags.
  Place extended result slicing in an appended statement variant.
- COMPOSITION / GAP. Verify native set ordering, nested limits,
  transaction classification, procedural substitution, repeated
  restart and actual previous-release data. Recheck durable service
  and normal warehouse and client gates on the corrected build.

#### Gap Registry after M39ac2s1

- EXISTS / HAVE. The catalog from cab47a5 decodes and re-encodes
  exactly. A newly written simple compound also reopened on cab47a5.
  I31 is resolved for the original schema. Exclude 08b8e8f.
- COMPOSITION / HAVE. Native lowering, separate inner and outer result
  stages, variable substitution and read classification passed. The
  current service recovered both extended views after SIGKILL.
- EXISTS / PARTIAL. Deploy matching readers before using QueryTail.
  An older reader cannot interpret that new variant. Physical two-node
  qualification, resource bounds, projection timing, the indexed
  C throughput gap and the I30 cursor declaration defect remain open.

### M39ac2t — Standard explicit cursor declarations

- EXISTS / HAVE. The declaration parser reads the name first.
  Live pending-order blocks returned ORA-01001 three times for
  CURSOR q IS. Reversing those two words made the same cases work.
  The compiler already emits cursor declarations, saves shadowed
  bindings, restores them on block exit, and handles OPEN/FETCH/CLOSE.
- COMPOSITION / GAP. Recognize an unquoted leading CURSOR, consume
  the name using the existing identifier parser, then share the
  declaration, query parser and native operations with the accepted
  name-first form. Keep quoted identifiers and noncursor declarations.
  No AST layout change. Parameterized cursors remain out of scope.
- COMPOSITION / GAP. Require a failing CLI regression first. Cover
  nested bindings, attributes and handled exceptions, ordered compound
  queries, procedures, and the previous declaration spelling. Compare
  trace block counts, live debug/release, sessions after SIGKILL and
  existing transaction, native execution and workload tests.

#### Gap Registry after M39ac2t

- EXISTS / HAVE. I30 resolved for nonparameterized cursors.
  Both declaration orders reuse the same stored syntax and machine
  code. Native status flags, nested exceptions, a quoted cursor name,
  a variable named cursor and ordered compound queries passed.
- COMPOSITION / HAVE. Recovered the procedure across process deaths
  and both reader versions. The earlier executable failed the new
  task-queue test. The fixed release recovered one committed change,
  discarded a pending one and rolled back the next invocation.
- EXISTS / PARTIAL. Parameterized cursors and other PL/SQL gaps remain.
  I32 and I33 track bare procedure calls and quoted scalar references.
  Worker throughput, resource controls and physical multi-socket
  testing remain open.
- EXISTS / PARTIAL. I34 tracks a repeatable 0.93% single-worker
  throughput loss in the release comparison. Isolate worker and
  per-table costs separately from the declaration fix.

### M39ac2u — Borrow prepared reads during native execution

- EXISTS / HAVE. Inspected Worker::compile and run, direct Plan,
  Projection and Frame, PreparedExpr scratch, lookup groups, reply
  lanes, the C point lookup, the earlier copy probe and table runner.
  The reference uses the indexed cell directly. The current read
  helper reserves 592 stack bytes and uses a 416-byte plan stride.
  The linker probe reports 2,551 copies of 408 bytes in trace A.
- COMPOSITION / GAP. Require the native projection to see the prepared
  slot array. Reproduce the address mismatch before the change. Keep
  the queue element in place until reply completion. Borrow slots,
  predicate scratch and ordering, preserve error and group lifetime,
  and release the completed entry without moving its payload.
- COMPOSITION / GAP. Measure visible copies again, including misses,
  ordering and sparse index controls. Compare fresh and reused buffers,
  table groups and full prepared execution with the same prior SQL and
  checked Clang on both seeds. Check all replies, reads and state,
  transaction rollback, member kills, mapped I/O and publication.
  Keep I34 separate unless direct evidence establishes its cause.

#### Gap Registry after M39ac2u

- EXISTS / HAVE. Native read sites use bound offsets and predicate
  storage in place. Both frozen workloads verified with 61.4–61.5%
  fewer linker-visible memcpy bytes. The full one-worker comparison
  recovered the earlier loss under I34.
- COMPOSITION / HAVE. Existing native kernels, live index probes,
  reply lanes and transaction rollback passed all checks. Keep the
  measured release and the independent timing controls together.
- EXISTS / PARTIAL. Four-worker performance remains sensitive to
  placement under I35. Address write-only and formatting shifts under
  I36. I16, I32, I33, physical multi-socket coverage and resource
  bounds remain open.
- COMPOSITION / GAP. Investigate the 1,800 prepared UPDATE sites and
  remaining 216- and 160-byte copies. In the C reference measure the
  cost of rescanning stock for repeated thresholds after the last
  write, and evaluate a range-count index built during execution.

### M39ac2v — Count low stock once in the indexed C reference

- EXISTS / HAVE. Inspected the generator, fixed-point C fixture and
  request bounds, row and projection helpers, native packed count,
  Worker order, reference.sh, check-workers.sh and replay checker.
  A diagnostic measured 100,000 stock row visits after New Order on
  both traces with 1, 4 and 16 workers. Stock Level took 103.03 µs
  at four workers in the separate phase diagnostic.
- COMPOSITION / HAVE. Keep the original scan strategy. In indexed
  execution, build cumulative counts from the committed-in-memory
  New Order quantities after its barrier. Use one writer before the
  Payment barrier. No later phase changes stock. Timing must cover
  all construction and requests and include worker launch and join.
- COMPOSITION / HAVE. Require a single pass in an instrumented test
  before optimizing. Test the strict comparison at every permitted
  integral threshold, including fractional stored values, negative
  values, upper and lower endpoints, and rejected request thresholds.
  Check all worker counts and both sanitizer modes. Compare both
  Clang releases with SQL prepared before execution on identical
  inputs, canonical reads and final tables. Keep timing probes separate.
- EXISTS / HAVE. Verified 1,000 visits, all worker counts, both seeds,
  fractional boundaries, ASan and UBSan, 720 release executions
  and 576 cache-placement controls. Four-worker indexed C gained
  5.83% across 60 pairs. Prepared SQL is unchanged.
- COMPOSITION / GAP. Measure whether the 100 packed native scans per
  seed justify an adaptive range-count index in SQL. Preserve the
  native-only path, invalidation and arbitrary SQL numeric values.
  Remaining UPDATE copies and general production gates stay open.

### M39ac2w — Native counts on compact integral groups

- EXISTS / HAVE. Reviewed owner requirements, packed SSE2 filters,
  numeric-key precision, bucket integer proofs, index invalidation,
  the native emitter, current tests and C counts. Both seeds make
  100 packed scans over 1,000 rows. The post-order quantities span
  23–100 and 20–100. A live 1,024-row signed test made 12 packed
  scans and one general native count after adding a NULL.
- COMPOSITION / HAVE. Extend the one version-local projection per key
  and measure. For groups of at least twice the 256-bin capacity,
  try a cumulative index centered on the first exact integer. Keep
  its size fixed. Preserve the SSE2 representation for wider and
  fractional groups and scalar native handling of NULL or wide keys.
  Reuse bucket proofs, invalidation, preparation and JIT publication.
- NEW / HAVE. Generate an x86-64 lookup for each comparison. Derive
  the integral cut from a finite threshold, clamp both ends before
  reading and complement for greater predicates. Prepare both paths
  because data may change. Test all fractional signs, exact limits,
  duplicates, invalidation on edits, key changes, appends and rollback.
  Inspect one-use cost and compare both traces before adoption.
- COMPOSITION / HAVE. The initial release regressed despite the focused
  count gain. Recheck the assembly after isolating the count builder,
  using the final prefix allocation directly and passing eligible
  integer cells through the existing bucket ID proof without a cast.
  Repeat the one-use and complete workload controls.
- EXISTS / HAVE. Verified generated counts in both normal and
  strict prepared execution, 273 debug and release tests each,
  2,400 independent counts and cold recovery while the writer
  retained an uncommitted version. Both seeds match on every reply
  and table. Four-worker throughput remains below indexed C.
- COMPOSITION / GAP. Isolate costs for the 500 ORDERS statements
  and 100 HISTORY inserts. Separate key build, ordering proof,
  mutation and reply formatting before changing another hot path.
  The remaining UPDATE copies, physical multi-node tests and
  compatibility gaps still preclude a production-readiness claim.

### M39ac2x — Reject delivered rows earlier in generated predicates

- EXISTS / HAVE. Inspected the hand-written pending-order queue,
  Plan::run, Frame::candidate, ordered proof cache, grid construction,
  predicate emitter, comparison functions, prior timing probes and
  filter template tests. Reordering just the NULL test in SQL 14,
  without changing the executable, cut ORDERS time by 7.35% in
  64 pairs (63 wins). Only the diagnostic changes the SQL text.
- COMPOSITION / HAVE. Isolate the INSERT, latest lookup, pending
  selection and update phases. Test the number of actual comparison
  calls on the current machine code before changing emission. Reuse
  the original pure filter shape, argument offsets, plan cache and
  early exit. No rewrite of unbound or volatile expressions.
- COMPOSITION / HAVE. Exercise mixed conjunctions, short rows, partial
  joins, scan order, FETCH FIRST, edits, rollback and NULL handling.
  Compare the unmodified traces and Clang controls with separate
  preparation timing. Check the per-table regression against both
  saved releases, the Docker gates and cold restart.
- EXISTS / HAVE. ORDERS recovered against both saved releases in
  96/96 triples. Two-key comparisons fell to 200 on each seed.
  Whole-workload throughput gained 1.17% across 180 pairs. Four
  workers are still short of indexed C and sensitive to placement.
- COMPOSITION / GAP. I38 covers separate table costs. Measure
  writes, assignment copies and cleanup in the same executable
  before changing their layout. The C queue still avoids 2,755 and
  2,865 completed-row visits. Investigate a version-safe way to skip
  those rows without hiding a reopened order or a changed key.
  Production readiness still requires physical multi-node and
  outstanding feature verification.

### M39ac2y — Borrow prepared updates during native execution

- EXISTS / HAVE. The worker owns all bound UPDATEs until consumed.
  VecDeque::front_mut and drain already serve SELECT. Keep the same
  lifetime boundary on success and error. SET slots remain in their
  existing contiguous buffer. Do not bypass constraints or undo.
- COMPOSITION / HAVE. Prove in a native worker that the predicate of
  the second write executes inside its queued binding. Borrow the
  bound predicate only until the mutation loop returns. DELETE owns
  its expression locally. Test change, rejection and rollback.
- COMPOSITION / HAVE. Count out-of-line copies on both inputs and
  compare the same prepared SQL with the prior release and Clang C
  using identical traces. Validate table groups, release, durability,
  client and HA paths before deployment.
- EXISTS / HAVE. The regression test saw the original binding
  address. The six UPDATE groups removed 536 bytes per execution.
  Overall median throughput changed by +0.40%. At four workers
  the duplicate controls varied more than the observed change.
- COMPOSITION / GAP. I40. Prove uniqueness against zero other
  rows at execution time. First exercise one-row snapshots, key
  edits, NULL and check failures, FK checks, append then collision,
  rollback and bound plans. Repeat the 912-allocation control.
- EXISTS / GAP. I38–I39. Attribute residual group timing changes
  including read-only ITEM without changing the workload. Physical
  multi-node, full compatibility and production qualification remain
  open. Keep preparation outside every execution interval.

### M39ac2z — Uniqueness with one live row

- EXISTS / HAVE. Reuse the existing bound UPDATE cell journal,
  WriteRules::validate_required and needs_row. The unique check
  compares against every row except the affected row. No possible
  competitor exists when the table has zero or one row.
- COMPOSITION / HAVE. Check cardinality on the live version inside
  Update::execute before collecting pending keys. Never cache the
  decision at binding. Keep all INSERT checks, the multiple-row
  path, row validation, row-length guards, snapshot isolation, last
  assignment validation and reverse undo. Test storage identity,
  key changes, NULL failures, append and collision in one prepared
  batch, rollback, composite keys, references and CHECK.
- COMPOSITION / HAVE. Repeat the 14 text and constraint variations
  and both single-group allocation probes. Compare precompiled
  traces and identical Clang inputs with placement controls.
  Kill a Docker member with a private key edit, then verify the
  prior committed key, payload and balance. Verify the full gates.
- EXISTS / HAVE. Both traces removed 900 allocations each.
  WAREHOUSE time fell 59.70% with 96/96 wins. I40 is resolved.
  Overall paired throughput rose 2.68%. Physical multi-node
  verification and parity with indexed C remain open.
- COMPOSITION / GAP. I41. Reuse the HA commit check for standalone
  parent edits. Test all eight failing write paths, private repair
  before commit, failure atomicity and rollback.
- COMPOSITION / GAP. I42. Preserve local JSON foreign keys across
  restarts without changing the existing HA serialization. Validate
  catalog round trips, compatibility and malformed data.

### M39ac3a — Check parent references at standalone publication

- EXISTS / HAVE. HA Transaction::finish validates child keys against
  the final snapshot using sql::validate_references. The local
  Store::commit and autocommit paths miss this step. All eight
  live parent-write cases left orphans. Snapshot rollback and
  typed table sharing already exist.
- COMPOSITION / HAVE. Share the final check across the two engines.
  Defer it inside private transactions so they may repair references.
  Validate before saving and retaining a candidate. On a failed
  standalone COMMIT keep the working state private for repair or
  ROLLBACK. Preserve the existing HA transaction and error contract.
- COMPOSITION / HAVE. For local autocommit parent edits only, use
  copy-on-write staging if the catalog has references. Preserve
  savepoints and the previous database on rejection. Keep the
  existing native statement dispatch, batch rules and no-FK path.
  Test UPDATE, DELETE, joins, MERGE, DROP, TRUNCATE, composite and
  NULL references, direct API commit, repair, rollback and HA.
- COMPOSITION / HAVE. Run debug and release, local file byte checks,
  the failing eight-path matrix, HA kill and restart, native SQL and
  matched Clang controls. Keep local JSON restoration (I42) separate.
- EXISTS / HAVE. All eight previously failing commands were rejected
  without losing the old data. Explicit commit could be repaired.
  Both builds passed 281 tests. HA rejected invalid commits and
  preserved references through Docker restart. I41 resolved.
- COMPOSITION / GAP. I42. The local JSON writer saves column flags
  only and decode_table defaults the table constraints. Preserve the
  active metadata, validate decoding and old files, and verify actual
  local restart and child enforcement without modifying HA snapshots.
- EXISTS / GAP. I43. Trace the one-worker timing decline with matching
  allocation and per-group controls. Physical multi-node coverage,
  native feature completeness and production qualification remain open.

### M39ac3b — standalone restart and I42

- COMPOSITION / HAVE. Reproduce with two real CLI lifetimes. Save versioned
  table records using the existing Column and TableConstraints serializers,
  preserve primitive rows with a local adapter and read legacy three- and
  four-field columns. Preserve table order, key precision, checked defaults,
  quoted text and transaction rollback. Prior missing metadata cannot be inferred.
- COMPOSITION / HAVE. Reject malformed catalog structure and unknown versions
  before serving SQL or seeding authentication. Stage both files before
  replacing a live catalog. Leave HA bincode, session-only objects and the
  prepared execution path unchanged. Compare the same two prepared traces
  with the previous build and both Clang variants. Recheck kill recovery,
  promotion, reset, clients and allocations. Separate gap for atomic local
  publication on interrupted writes and concurrent access.
- COMPOSITION / HAVE. A follow-up corruption probe changed a local key
  name in the file. A second probe renamed the SQL child column. Both
  allowed parent deletion. Check binding of all local and referenced key
  columns before saving and at load. Stage standalone schema edits through
  the existing detached candidate to avoid an unreadable committed file.
- COMPOSITION / HAVE. The memory shell reproduces the same rename defect.
  Bind foreign key slots once per declaration for the commit scan. Use
  the same resolver for a single row, including nullable keys, implicit
  primary keys and rejection of missing and repeated columns. Recheck
  empty-child renames under memory and after HA restart.
- EXISTS / GAP. I43 still requires controlled attribution. I45 requires
  fenced standalone replacement and failure injection. Physical multi-node
  validation, capacity limits and full language coverage remain outstanding.

### Standalone atomic publication and NUMA verification

- COMPOSITION / HAVE. Reuse Linux file locking and the HA file-sync sequence.
  Hold a directory lock before reading and until Store drop. Create a
  private snapshot on the same filesystem, sync it, replace db.json,
  and sync the directory before replying. Keep a failed store unavailable
  to SQL until a fresh open resolves the disk state.
- COMPOSITION / HAVE. Reproduce stale-writer and direct-truncation failures.
  Cover abandoned staging, interrupted open transactions, successful
  recovery, and injected write, sync and rename errors. Use disposable
  databases. Retain the legacy catalog reader.
- EXISTS / HAVE. Physical node 0 ran in Docker with CPUs 1 and 65.
  The guest verified separate CPU and memory masks and takeover.
- EXISTS / GAP. The physical two-node command rejected node 1 before
  starting any container. The current host exposes a single memory node.
  A system with multiple exposed physical nodes is required.
