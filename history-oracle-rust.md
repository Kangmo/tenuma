# oracle-rust history-oracle-rust.md — dated worklog (oldest → newest)

## 2026-12-22 — M0 `5f4e6a7`

Scaffold committed: pure-std `oracle-rust` project (binary `oracle`), CLI, TTC transport,
auth surface, from-scratch SQL engine (lexer/parser/executor/store), `.gitignore`, `oracle-rust-req.md`,
`oracle-rust-plan.md`, 3 tests green. Artifact: Oracle Database 23ai free RPM
`oracle-database-free-23ai-1.0-1.el9.x86_64.rpm` sha256 `82ef77041a2dba635f11ed08d472f9d8ca8ad41d6e6fcd179445b152e857639c`; main server binary
`dbhomeFree/bin/oracle` 522 MB, setuid, **not stripped** (symbol-rich). REA set up
(Node v24.24.0 in `work/node/`); evidence captured in `work/notes/`.

## 2026-12-22 — M1 `10a5936`

Transport + SQL engine committed: TCP listener on 1521, TTC packet layer (13-byte header,
CRC32) with greeting/login/query exchange, `extract_sql` dispatch, and the full SQL engine
over the file store with journaling. 4 tests green:
`crud_roundtrip`, `transaction_rollback`, `dual_select`, `encode_parse_roundtrip`.
`SELECT 1 AS x FROM DUAL` → `1 rows selected.` / `x` / `1` (raw client verified).

## 2026-12-22 — M2 `adb6a3f`

Docs + review committed: `docs/DESIGN.md`, `oracle-rust-exp.md` (experience + issues ledger),
`oracle-rust-review.md` (mental-trace ledger), updated `oracle-rust-plan.md`; added `transaction_rollback`
and `encode_parse_roundtrip` tests. Review reproduced and fixed two real defects (inverted
DELETE retain; `Bool(false)` treated as true) plus two decode bugs (table-name extraction,
group splitter). Raw client round-trip re-verified.
2026-12-22 — late milestones
  * 99c1a35 — feat: multi-table JOIN select support (tables: Vec<String>, FROM a JOIN b ON)
  * ae7d0b9 — chore: remove generated antlr files from tracking
  * 9da3393 — chore: ignore generated antlr output dir (work/generated)
2026-12-22 — join execution + ANTLR grammar
  * 1963c2c — feat: multi-table JOIN execution (join_on condition over primary rows, Scan carries combined rows)
  * 99c1a35 — feat: multi-table JOIN select support (tables: Vec<String>, FROM a JOIN b ON)
  * ae7d0b9 — chore: remove generated antlr files from tracking
  * 9da3393 — chore: ignore generated antlr output dir (work/generated)

## 2026-12-23 — M10 `1637047`

SQL surface completion committed: lexer (identifier uppercasing, Op vs Punct
token kinds, '' doubling), parser rewrite (DISTINCT, aliases, INNER/LEFT/
RIGHT/FULL/CROSS JOIN ON/USING, IN/LIKE ESCAPE/BETWEEN/IS NULL, NOT, AND/OR,
GROUP BY/HAVING, multi-key ORDER BY, LIMIT + FETCH FIRST, FOR UPDATE parse,
UNION/INTERSECT/MINUS/EXCEPT with ALL, constraint-trailer CREATE TABLE,
INSERT column lists, subquery/WITH rejected with ORA-style errors), executor
(3-valued logic, LIKE matcher, aggregates COUNT/SUM/AVG/MIN/MAX, DISTINCT,
multiset set ops, scalar functions, real DESCRIBE/SHOW), IR (join-kind-aware
base rows with NULL-extension, qualified refs, GroupBy op, ORDER BY resolution,
recursive compound queries), store (DATE tycode 3, parse_col field-consumption
fix, phantom-group decode fix). 7 defects found and fixed during desk-check and
the test loop (oracle-rust-review.md M10 ledger). 16/16 tests green. Grounded in the
Oracle 23ai SQL Language Reference (SELECT / Conditions / Set Operators).

## 2026-12-27 — M11–M17, benchmarks, docs refresh

M11a–l (correctness traps, subqueries/CTEs, window functions, MERGE,
constraints, indexes, DDL completion, ANY/ALL, sequences, REGEXP_*),
M12 PL/SQL interpreter, M13 expression MLIR, M14 x86-64 JIT,
M15 PL/SQL statement codegen, M16 PL/SQL CASE, TPC-H/TPC-C harnesses
(Q1/Q5/Q6/Q12/Q22 all ok; TPC-C 600/600), M17a–f SQL gap closure
(INSERT ALL/FIRST, grouping sets, CONNECT BY, PIVOT/UNPIVOT, SYNONYM/
TYPE, date/aggregate functions, LATERAL/TABLE(), limited MODEL,
ORA-00900 fallbacks), and doc naming corrected to `oracle-rust-*`.
56/56 tests green. Then `oracle-rust-req.md` and `oracle-rust-plan.md`
rewritten to the M17 state, `oracle-rust-issues.md` created (9 open
issues, I1–I9), and `oracle-rust-handoff.md` written for the CTO.

## 2026-12-27 11:32 KST — Resident database investigation
- Owner directed work here from ubuntu-maintenance and specified the CTO handoff. Baseline dded94b has two existing untracked benchmark data directories. Preserve them. Run tests and benchmarks in isolated work/resident subdirectories with bounded memory after earlier host OOMs.
- Read AGENTS, handoff, req, plan, issues summary and experience. Indexed src and traced exec_stmt callers and callees with codebase-memory-mcp. Inspected store.rs, sql/mod.rs, sql/ast.rs, sql/plsql.rs, mlir.rs, native.rs, net.rs, auth.rs, main.rs, both benchmark drivers and work/test_server.py. The current TNS handler only answers CONNECT. The legacy test expects an unsolicited greeting. Reuse run_sql_with in a local stdin session, keep TNS unchanged.
- CLI rejected --memory. strace of transaction_rollback showed four truncating db.json opens for CREATE, INSERT and rollback. begin serializes all tables, mutate and commit both write. INSERT copies all previous rows per candidate. build_base scans every pair, then execute_ops clones inputs. Started baseline binaries in work/resident/before.
- Host exposes node 0 and a restricted CPU mask. numactl --membind=0 works. Inspected pinned libc 0.2.192 linux_l4re_shared.rs and x86_64/not_x32.rs, Linux mempolicy.h and sysfs. No NUMA helper in project. Reuse libc and Linux thread policies before allocation, Arc::make_mut for typed table snapshots and existing SQL evaluation. No host settings changes.

## 2026-12-27 11:37 KST — M24 storage and placement gate
- Red: old server rejected --sql and --memory. Store::memory and Server::memory were absent. New debug gate passed 58 library and 6 integration cases plus the explicit kernel-policy test. Strace with taskset CPUs 1,65 confirmed no database opens or mkdir, unchanged allowed mask, successful bind/interleave, and rejection of node 1 on the host. Existing test directories and untracked benchmark data left alone.
- Implemented memory by default, explicit -d, local single-session --sql, typed transaction/savepoint snapshots with shared Arc tables and automatic statement completion. Both benchmarks use volatile stores. Policy setup precedes allocations and worker creation. Rechecked req and plan. Existing wire protocol and advanced SQL limitations remain separate.
- Verified disposable two-node QEMU guest (Ubuntu 7.0.0-56, no network or host disks) with SQL inserting a 1 MiB value. /proc/PID/numa_maps reported 388/385 heap pages interleaved and 769/773 on node 1 under bind with CPU 1. Pinning to CPU 0 rejected node 1 with status 2. Work evidence in work/resident. Capture 1 is the new SQL session.
- Fresh dded94b baseline in separate directories: TPC-H load 42.332 s, Q5 1946.826 ms, total 2157.864 ms. TPC-C load 8.370 s, 600/600 at 8.17 txn/s. Remaining M25 targets are DML copies, selective scans and equality joins.

## 2026-12-27 11:38 KST — M25 preflight
- Re-read req/plan and experience. Traced build_base and validate_candidate with the graph and inspected parser.rs, STOP_KWS, sql/mod.rs, mlir.rs, mlir/expr.rs, codegen.rs and the loose existing join tests. Interactive fixture joined NULL to NULL in FULL USING and produced 12 rows instead of 2 in NATURAL. Capture full baseline query values separately from benchmark timings using the original release library.

## 2026-12-27 11:40 KST — M25a equality joins
- Printed JoinSpec in a scratch Rust driver to isolate parser misbinding. Four red cases reproduced NULL matching, wrong composite/NATURAL matches and empty scans. Reused resolved owners and cmp_val, kept ON residuals, qualified equality hash candidates, stable bucket order, fallback for mixed keys, Seed for precomputed input. Exact interactive cases now give six FULL rows including two unmatched NULLs, two NATURAL matches and zero filtered rows. Capture 2 shows the FULL case.
- All original SQL, PL/SQL and listener tests still green. TPC-H control values captured for five queries via original release library in work/resident/before-full. DML and scan work remains.

## 2026-12-27 11:41 KST — M25b preparation
- Reindexed the 04570e8 join callers and traced eval_jit from sql::eval through codegen_type and lookup_compiled. Every row formats its expression, locks the cache, clones variable names and allocates a frame. Reuse the existing evaluator with a retained frame and lowered fallback. The scratch row-address trace changed all three row buffers on a one-row UPDATE. Regression reproduces on 04570e8. Existing constraints, mixed predicates and ROWNUM serve as controls. Re-read the resident requirements and plan.

## 2026-12-27 11:44 KST — M25b execution and M26 finding
- Sparse-update regression passed after staging changes. INSERT paths borrow validation candidates and reuse the existing row builder. SQL filters prepare native and MLIR paths once. Bare COUNT(*) without filters uses table length, filtered counts avoid row copies, and grouping hashes positions in encounter order. Debug tests passed and release gate started with 4 GiB runtime limit in isolated directories.
- Additional live probe through --sql showed 0, 1024, 2048, 3072 and 4096 anonymous RX pages at successive 1024-statement intervals with one row. codegen.rs intentionally retains SQL mappings for process lifetime. Added M26 to the plan and requirements. Separate PL/SQL block cache is outside this SQL expression change.
- Release gate passed 59 library, 13 standard integration and 1 explicitly run NUMA test. All five complete TPC-H query results compared byte-for-byte with pre-change output. M25b working tree on 04570e8 measured 148.644 ms total (Q5 57.921 ms), TPC-C 600/600 at 739.21 txn/s with identical initial table counts. No data directories created. See work/resident/after. Capture 3 records the local sparse-update session.

## 2026-12-27 11:45 KST — M26 reproduction
- Reindexed M25b, traced all six validate_candidate callers and Prepared::new through lookup_compiled and compile. Inspected plsql_codegen.rs and confirmed it duplicates the same allocation and intentional leak. A second isolated run of 4,096 distinct DBMS_OUTPUT blocks retained another 16 MiB. Both growth tests fail independently. Consolidate the duplicate code using separate caches for the different signatures. Prior release query and transaction gates were green.

## 2026-12-27 11:49 KST — One NUMA node per Docker container
- Owner requested Docker tests with one NUMA node assigned per container. Physical host exposes only node 0. Ran disposable, networkless, read-only Docker with CPU list 1,65 and --cpuset-mems=0. SQL in auto worked. Explicit MPOL_BIND and INTERLEAVE returned EPERM with Docker's built-in seccomp. Do not change host filters or widen capabilities. Use single-node cgroup placement and auto.
- Set up a two-node QEMU guest with no disks or networking using installed Docker, BusyBox and Ubuntu kernel. Run Docker inside it with independent containers each assigned its own matching CPU and memory node. Guest daemon first required a proxy binary. Disabled the unused guest userland proxy along with bridging and external networking.
- Guest 7.0.0-56 with Docker 29.10.2 ran two simultaneous independent containers on CPU/memory pairs 0/0 and 1/1 under stock seccomp. Docker inspect and /proc showed the intended restrictions. Each inserted a 1 MiB value and read one row. All 261 heap pages were on its own node in each container. Fixed the guest readiness probe to use /var/run/docker.sock. Test evidence work/resident/vm25.log.

## 2026-12-27 11:52 KST — M26 bounded cache
- Both SQL and PL/SQL mapping probes plateaued at 1,024 4 KiB pages after 4,096 statements each. An evicted expression still ran correctly before its final reference dropped. All 61 library, 15 integration and 1 kernel placement test passed in release. Five full TPC-H outputs byte-identical. Sum 150.531 ms, Q5 53.578 ms. TPC-C 600/600 at 734.58 txn/s. Capture 4 shows SQL and PL/SQL in one session. Remaining gate is Docker release retest.

## 2026-12-27 12:13 KST — M27 Docker gate
- Physical node 0 passed on CPUs 1 and 65. Docker 29.10.2 inside a two-node Ubuntu guest simultaneously tested CPU/memory 0/0 and 1/1. Both release processes read back their own node tag and 1 MiB value, reported 1,542 heap pages exclusively on the assigned node and rejected the other node. Test script rejects repeated nodes, impossible CPU or absent node. No production container modified. Capture 5 records the release SQL run.
- Updated tracked reports for engine 2f48ffe. TPC-H total 155.154 ms and TPC-C 687.61 txn/s on the single-node host in volatile mode. Owner now requests redundancy, ACID and actual container-kill recovery. Add a separate durable mode.

## 2026-12-27 12:16 KST — M28 design and live red
- Release --ha returned unknown option. Local SQL confirmed one-row insert and PK rejection. Inspected store.rs, sql/{mod,ast,plsql}.rs, main.rs, tests/docker-numa.sh, std file locks, cached bincode 1.3.3 config and serde_core Arc implementations. Reuse existing evaluator, table snapshots and libc constraints. Legacy JSON lacks a durable atomic commit boundary and omits metadata. Add typed mirrored changed-table snapshots and synchronous publication. The shared local kernel and directory are required failure-domain boundaries.

## 2026-12-27 12:20 KST — M28 process gate
- Local release rejected --ha before the change. Both new subprocess tests failed with exit 2. Added the service and typed publication, foreground SQL client and snapshot transactions. Live transfer moved 50 between two accounts, then rejected an overdraw with ORA-02290 and retained 50 and 150. Verified writer fencing, conflicting transactions, foreign keys, PK, isolation, savepoint and sequence behavior, kill and promotion, reload, corrupt replica fallback and fail-closed behavior.
- The additional FIFO probe observed the real writer descriptor after both replica syncs and killed the process before CURRENT replacement. Recovery saw exactly the earlier commit. All four process tests and the existing debug suite passed. Release gate running under build caps.
- Release gate passed 61 library, 19 integration and 1 explicit kernel policy test. All five adapted TPC-H result sets remained byte-identical and the volatile TPC-C rerun completed 600/600 at 671.72 txn/s. A release transfer committed on member 0, reopened on member 1 and retained balances after a constraint failure. Capture 6 maps to this SQL session.

## 2026-12-27 12:23 KST — M29
- Post-commit graph review for e37a137 covered serve, execute, refresh and Storage.publish. No remaining defect on the exercised paths. Docker HA script missing on preflight. Extracted topology checks and loader staging for shared use. Repeated-node input rejected before launch. Testing the same release in the two-node Docker guest.
- Two Docker HA runs passed. Final guest used Docker 29.10.2 on two virtual NUMA nodes. Member 0 ran with CPU/memory 0/0 and member 1 with 1/1. At generation 3 both confirmed committed rows 1 and 2 through the service and standby log. An open insert of 99 remained invisible. Killed 0, promoted 1, checked rows 1 and 2. Duplicate PK caused ORA-00001 and aborted COMMIT with ORA-02091, dropping row 55. Restarted 0, committed row 3, observed standby generation 4. Killed 1 and checked rows 1, 2 and 3 on 0. Killed 0 as well, started 1 cold and checked the same rows. All three Docker kills reported 137. Guest shared storage survived container exits in the guest filesystem. Native disk-backed process tests ran separately. No host power loss tested.
- The physical Docker probe on CPUs 1,65 and memory node 0 passed with 1542 local heap pages. Guest placement probes each had 1542 local heap pages. Final logs under work/resident/vm.log and work/resident/ha-final.log. Capture 7 records a local release-process SIGKILL and takeover with an uncommitted insert.
- Reran both adapted volatile workloads at e37a137. Five byte-for-byte comparisons passed. The sum of five query medians was 146.924 ms vs 2157.864 ms before M24, Q5 56.246 ms vs 1946.826 ms. TPC-C finished 600/600 at 674.58 txn/s vs 8.17 txn/s. These comparisons include moving from legacy file-backed execution to volatile execution, on one physical NUMA node. They do not establish durable throughput.

## 2026-12-27 12:34 KST — published in-memory benchmarks

- For the owner’s benchmark search, checked the local e37a137 reports against original papers. These are research workloads. The single-worker, 600-transaction mix here and five reduced SQL queries with 13,027 LINEITEM rows cannot be ranked against them. Measure durable and volatile modes separately on matching inputs, worker counts, CPU placement and SQL.
- [FOEDUS, §9.2, Table 2](https://15721.courses.cs.cmu.edu/spring2017/papers/24-nvm/p691-kimura.pdf#page=10) used DRAM, serializable transactions and logging to emulated 5 μs NVRAM. At 60/240 physical cores FOEDUS achieved 3.659/13.897 million txn/s, Silo 1.868/5.757 million and H-Store 55,300/35,200 txn/s. These are aggregate mixed TPS, distinct from [TPC-C New-Order tpmC](https://tpc.org/tpcc/faq5.asp).
- [SiloR, Figure 5 and §6.4](https://read.seas.harvard.edu/~kohler/pubs/zheng14fast.pdf#page=10) used 28 workers for modified TPC-C. Durable 548k txn/s versus volatile 592k. Cold reconstruction of 72.2 GB of records from checkpoints and logs took 211 s. That measures restart, separate from standby promotion.
- [HyPer, §5.2, Tables 1–2](https://db.in.tum.de/~leis/papers/morsels.pdf#page=9) at TPC-H SF100 reported a 15.3 s query sum on four-socket Nehalem EX. On four-socket Sandy Bridge EP, NUMA-aware execution gave a 2.40× geometric mean speedup over OS placement and 1.58× over interleaving.
- [Umbra, Table 2](https://db.in.tum.de/~kersten/Tidy%20Tuples%20and%20Flying%20Start%20Fast%20Compilation%20and%20Fast%20Execution%20of%20Relational%20Queries%20in%20Umbra.pdf#page=17) used one thread at SF0.01. Summed the 22 published rounded total times including preparation. Umbra 28.98 ms, MonetDB 36.47 ms, HyPer bytecode 132.54 ms and DuckDB 194.49 ms. The same query numbers as our five sum to 6.02, 11.31, 26.93 and 33.59 ms respectively, with different SQL and data. The DuckDB build was aec86f6. Do not extrapolate to current versions.

## 2026-12-27 12:45 KST — M30 preflight
- Inspected store.rs, codegen.rs, mlir.rs, mlir/{join,expr}.rs, sql/{ast,mod}.rs, both benchmark sources, existing snapshot/hot path tests and the Rust System allocator. Kernel perf_event_paranoid=4 refused task-clock. Kept the host policy unchanged and profiled real release workloads with an allocation counter in an isolated runner. Saved control binaries under work/resident/m30/base.
- One warmup query each allocated Q1 642214 times, Q5 906005, Q6 130621, Q12 342918 and Q22 57702. Q22 requested 90052946 bytes. Delivery updates took 221 ms, NewOrder lookups 178 ms, OrderStatus reads 151 ms and NewOrder updates 97 ms including instrumentation. The scan still clones matches, aggregates build temporary vectors, numeric programs are looked up per value, joins repeat wide payloads and IN subqueries expand into per-row constant frames. Reuse existing JIT, IR and SQL constraint paths. Gates use uninstrumented timings.
- TC-15 failed on the control binary with 2306297, 2281634, 4390337 and 6713508 requested bytes for aggregate, projection, join and membership respectively on 512 rows. Implemented numeric position lookups keyed to Arc table versions, stable scan binding, a reusable SSA frame, constant membership hashing, borrowed projections, streamed aggregates and USING column pruning. The debug suite passed including the allocation regression, snapshot and failover paths. Running instrumented differential probes before the final release gates.
- First release differential matched all 14 files. Q5 still requested 15887771 bytes and the added text-filter test reproduced 4209260 bytes of copies. Added borrowed WHERE evaluation, safe inner-join filtering, session reuse and two-client checks. The revised debug suite passed with 62 library tests. The resource-capped release suite runs serially with the benchmark and Docker gates.

## 2026-12-27 12:56 KST — M30 measurements
- 62 library tests, 24 regular integration tests and the explicit Linux NUMA policy test passed in release. The SQL session pinned to node 0 returned totals 9, 12 and 38, then 18 and 21 for the two rows in the updated group. Capture 8 records this fixture.
- Compared the previously built e37a137 engine (HEAD 1100401 with documentation changes only) and M30. Five fresh runs of each binary pinned to logical CPU 2 on physical node 0, alternating which binary ran first. No generator, SQL, harness, transaction mix or build profile changes. Compared byte-identical results for Q1, Q5, Q6, Q12 and Q22, and all nine final TPC-C table bodies from separate instrumented processes. Every timing run verified identical initial row counts and 600/600 transaction completions.
- TPC-C adapted txn/s, control [786.43, 795.80, 762.31, 782.22, 705.54], M30 [7639.64, 7386.00, 7515.20, 7379.65, 6940.87]. Medians 782.22 → 7386.00, 9.44×. TPC-H adapted sum of query medians in ms, control [133.047, 133.122, 134.212, 137.762, 132.550], M30 [8.621, 8.035, 8.049, 8.211, 7.878]. Medians 133.122 → 8.049, 16.54×. Median load times 72 → 70 ms and 155 → 156 ms respectively.
- One instrumented warmup for Q1/Q5/Q6/Q12/Q22 requested 518235/4248124/26275/186913/1203963 bytes. Separate measurements under work/resident/m30. These measure volatile single-thread execution and exclude HA publication, network traffic and official TPC validation.
- Physical Docker test passed on node 0 and CPUs 1,65. Two virtual nodes in the Linux guest passed with one container each, 1286 measured heap pages local on each node. Three targeted SIGKILL exits, promotion, rejoin, PK rejection and rollback, failback and cold recovery passed. Acknowledged rows remained intact and the unfinished row was absent.

## 2026-12-27 12:58 KST — M30 report and review
- Reindexed and traced 383fc65, inspected capture 8 and verified that neither benchmark source changed. Updated work/tpcc/results.md and work/tpch/results.md from the actual runs with median overall results, numbers 2 and 3 respectively. Recorded all five pairs. The harness captured the precommit HEAD while the new code was under test, so the annotated engine revision now identifies the verified source commit. No timing values were altered.

## 2026-12-27 12:59 KST — single-node crash check
- Host node 0, CPUs 1 and 65, work on ext4. Inspected Docker setup and HA probe plus the service's publication and recovery paths. Existing HA probe rejects a single argument. Reuse the launcher, socket, kernel checks and SIGKILL verification. No standby, no guest and no production containers involved.
- Interactive check with the release service as PID 1, bound to physical node 0 and CPUs 1,65. First terminal wrapper had a stopped process group under timeout, confirmed with ps. Used timeout --foreground for the interactive client. Member 0 acknowledged two commits. Writer saw private rows (1,0),(99,300), concurrent reader saw (1,75),(2,225). Verified process and mount, then Docker SIGKILL exited 137. New PID 298318 replaced 296505 on generation 4 and returned (1,75),(2,225). New insert committed at generation 5.
- Automated single-member probe passed on the release binary from 383fc65. Two Docker SIGKILL exits with code 137. Recovered acknowledged balances at generation 4 and kept an additional committed row (3,50) at generation 5 after another crash. The script returned zero and removed its disposable container. Evidence in work/resident/m31/first.log. Capture 9 maps to a second run of this probe.

## 2026-12-27 13:08 KST — M32 and M33
- Owner explicitly requested a PL/SQL subagent. Activated one, coordinated exclusive build access. The owner then required machine code. Inspected src/sql/plsql.rs, src/plsql_mir.rs, src/plsql_codegen.rs, src/jit_cache.rs, src/sql/mod.rs. The numeric fast path falls back to statement and expression walkers. Reuse the W^X publisher, typed operations, scalar builtins and query engine. Agent covers statements and numeric exits. Parent covers expressions and argument binding. Three red CLI tests from the agent show the missing native execution evidence.
- Read the primary TimesTen, Volt, SingleStore and audited Exasol results. Their units and configurations differ. No equivalent vendor runtime is installed. Inspected both src/bin drivers, work/resident/m30/probe.sh and local libsqlite3. Froze the measured release rlib under work/resident/vendor to compare both drivers on the same CPU without changing the product or adding dependencies.
- M32. The scratch Rust adapter in work/resident/vendor used the installed SQLite C ABI and existing drivers. Tested the live harness first and ran five alternating pairs under one CPU. Verified 14 outputs plus the indexed arm's nine tables each round. No mismatches. Same-DDL and indexed controls bracket the local OLTP result. See oracle-rust-benchmarks.md. Capture 10 maps to the measured CLI.
- 13:11. New scope includes SQL. Examined src/mlir.rs, mlir/{expr,resident,filter,join}.rs, sql/mod.rs and codegen.rs. Prepared values can enter an opcode loop, aggregate expressions recurse and operator pipelines dispatch each step. Ran both fixtures on the existing release CLI. Output correct, two new tests red with zero trace events. Use the shared typed emitter and lower once before the machine code executes.
- M33 13:15 KST. Agent now inactive. Integrated the shared emitter, procedural compiler, native block and scalar caches, grouped expressions and typed scalar builtin arguments. The first joint gate proved native expressions ran but the M34 statement trace was still red. The final M33 debug gate passed 95 tests, including the fifth PL/SQL test for nested cursor scope. Interactive output HI!, hit, case, caught, Function created, call=6. See work/resident/vendor/latest.log and trace. Capture 11 uses this fixture.
- Reindexed src after ab674a3. Traced execute_pl_block, invoke_routine and inspected pipeline fusion in src/mlir.rs, resident.rs, filter.rs and statement DML in src/sql/mod.rs. M34 red fixture previously reported 0 of 7 native statement entries. Preserve per-statement row staging while replacing runtime operator dispatch and compiling predicate branches.

## 2026-12-27 13:22 KST — M34
- Reproduced FETCH FIRST 0 ROWS WITH TIES integer underflow on the M33 debug binary. The pipeline indexed limit minus one for a zero limit. Skip cutoff inspection for zero rows. Native SQL tracing now returns seven statement invocations for the mixed fixture.
- The original mapping probes failed with 4198400 retained bytes each. One new statement site had been added to a full 4 MiB cache. Split the retained mapping budget across the four ABIs and reserve space for statement and operator sites. Changed the typed scalar cache to a process-wide cache to avoid multiplying the limit by client count. Kept the tests unchanged.
- The old write test showed no generated back edges or compound entries. Added native staging and predicate loops for INSERT, UPDATE and DELETE and a postorder program for compound queries. The mutation frame requires the input statement to outlive its short store borrow. Rust's lifetime checker identified the missing constraint. Debug gate passed. The debug differential matched the 14 frozen workload outputs.
- Inspected remaining syntax traversals. Window projection rebuilt an AST per row and PRIOR rebuilt it per candidate. Replaced both with input slots. Collect sort keys once, and keep parent values on an explicit DFS path. The analytical test failed on absence of generated inputs before this change. All 99 default debug tests passed. Running the release and physical policy gates.
- M34 13:25 KST. 99 release tests plus explicit kernel placement passed. All 14 results matched byte for byte. Traced actual anonymous RX mappings of an isolated SQL child with objdump. In both builds the mixed block had 8 calls and 13 branches in 297 bytes. UPDATE emitted a 122-byte loop with a predicate branch and a back edge. INSERT emitted 83 bytes. Original binaries saved under work/resident/vendor-new/current. Both host Docker placement and single-member crash probes passed. First five alternating rounds showed 5769.74 mixed ops/s with JIT and 7191.53 on the M30 binary. Host load also moved SQLite times across rounds. A bounded strace of 256 changing keys counted 264 PROT_EXEC publications. Plan M35 to remove this cost. Capture 12 maps to M34.
- Two-node virtual NUMA gate passed. Docker members restricted to 0:0 and 1:1. Three SIGKILL events, promotion, rejected duplicate and aborted transaction, rejoin, failback and cold recovery at generation 4. Evidence in work/resident/vendor-new/vm.log.

## 2026-12-27 13:26 KST — M35
- Inspected src/codegen.rs, plsql_mir.rs, plsql_codegen.rs and jit_cache.rs. The SQL emitter used a debug tree string as the key, embedded numeric values directly, and allowed two-argument ROUND on a one-argument libm call. CLI round(2.345,2) returned 2. The frame pointer in rdi needs preservation around libm calls as subsequent constants now use frame loads. Use the existing typed JIT for precision ROUND. Bind literals in the numeric frame, reuse code keyed by emitted kernel and column layout, and preserve the original eviction test with varying column layouts.
- M35 tests reproduced separate Arc allocations and Int(2) for ROUND(2.347,2). Numeric kernels now address frame parameters after bound columns and serialize bytes plus column order for exact cache identity. Use the same binary key type for numeric blocks. Push and restore rdi and align the stack for every libm operation. Two-argument ROUND goes directly to the typed JIT. The full debug suite passed 101 tests. The same 256 point lookups published 8 RX mappings in place of 264 with identical stdout.
- M36. Frozen control harness depended on ignored scratch files. Added a standalone optional runner under tests/benchmark reusing the source drivers and original adapter. Its verifier test first failed with an unavailable same_rows function. The new verifier rejects missing rows and columns, changed text, numeric mismatches, missing tables, workload errors and driver drift. The host libsqlite3.so.0 is linked only with generated control binaries. No package or new checkout is needed.
- M35. Release suite passed 101 plus one. Debug and release reduced 256 point lookups to 8 RX publications. All five adapted TPC-H queries and the nine final tables were byte identical. The same-host paired stock binaries improved from 7536.68 to 11207.66 mixed operations/s. The five-query latency sum moved from 7.881 to 7.859 ms, within run variation. Live probes returned 2.35 for ROUND(2.347,2) and 12,11,3 on libm expressions. Physical NUMA and the two single-process crashes passed with the final build. Capture 13 maps to the mixed kernel probe.
- Final VM test passed separate Docker node masks and HA promotion, rejoin, failback and cold recovery after three kills. See work/resident/m35/vm.log. The host is still single-node.
- M36 13:31 KST. Verified the result checker and five paired rounds with tests/benchmark/compare.rs and adapter.rs. All 115 output comparisons passed. Median mixed ops/s were 10432.54 for oracle-rust, 2676.73 for same-DDL SQLite and 16125.75 for indexed SQLite. Query totals were 8.740 and 21.168 ms. Control driver and stock binary results are reported separately. The release library from cargo build matches the one supplied to the driver. Capture 14 maps to the final release CLI check.
- 13:32 KST closing review. Confirmed the benchmark caller graph, inspected captures 12 through 14 and checked the complete diff since 174f2a3. Five rounds verified. Only the pre-existing work/tpcc/data and work/tpch/data remain untracked. Further Oracle syntax work remains in oracle-rust-plsql-gaps.md.

## 2026-12-27 13:38 KST — M37
- Revalidated 311f0d3. Retained the original release binaries and library under work/resident/m37/before. Existing untracked work/tpcc/data and work/tpch/data left alone. Inspected src/bin/tpcc.rs, tests/benchmark/{compare,adapter}.rs, src/store{,/lookup}.rs, src/sql/mutation.rs, src/mlir/resident.rs and the M35 allocation trace. No existing hand-coded C TPC-C reference. Reuse the driver and workload generation with untimed probes. Record original SELECT results and final state at cent precision. Keep the original workload SQL separate from the C program.
- 13:41 KST. The missing fixture check and tests/benchmark/tpcc/check.sh failed before implementation. Reused compare.rs replacement guards. Exported nine tables, 30 setup statements, 600 typed operations, 4,851 SQL statements and 2,551 reads. Replayed text and parsed forms with independent Store loads. Both matched. Removing a read, table header or SQL operation and changing a payment counter were detected. Existing compare.rs test passed. Capture 15 maps to the native CLI.
- 13:45 KST M38. No C reference available at the interactive and automated gates. Reused the seeded SQL fixture, schema and operation definitions. Added C17 pthread scan and indexed workers. The shared warehouse matched all nine tables and 2,551 reads for 1/2/4 threads and under address and undefined-behavior sanitizers. Checked malformed inputs and a changed payment. Frozen trace work/resident/tpcc.wKq3rf28. Eleven alternating rounds in work/resident/m38/runs.log. Median indexed C 1,424,025 ops/s single worker, SQL text 10,646, parsed SQL 14,206. Capture 16 for this milestone.
- 13:46 KST M39a. Inspected select_rows, expand_select, Batch::scan, PreparedExpr, codegen::Prepared, Store::candidates, emitter and resident::scan. M35 warm stock and price probes allocate 224 and 119 times, including repeated schema clones. Live CLI showed the existing Scan, Filter, Project pipeline only. C binds direct row positions and reads just the required cells.
- 13:49 KST. Native loop regression failed with zero specialized sites before implementation. A debug build passed 102 tests. The live point fixture retained identical output and traced width-two projections (188 bytes) and count loops (122 bytes). Checked the current HA refresh and publication path for backup support. The previous binary rejected --backup as unknown.
- 13:50 KST. Release and explicit NUMA gates passed. Owner requested fully optimized Clang. readelf confirmed the previous C binary was GCC 15.2. Inspected local Clang 21.1.8, compiler-rt, llvm-profdata and the linker dry run. The matching LLVMgold plugin supports full LTO on this host, targeting znver2.
- 13:51 KST M39a. Frozen SQL replay improved 10,965.86 to 14,721.46 ops/s and pre-parsed replay 14,548.99 to 22,404.47. Seven stock driver pairs improved 11,459.45 to 15,503.60 ops/s. Analytical sum rose 7.699 to 7.856 ms. All 14 original outputs matched. Allocation probes show NewOrder read bytes down from 33,676,851 to 7,772,560. Capture 17 for resident projection and count execution.
- 13:52 KST. Physical node 0 Docker placement and single-node recovery passed. Two virtual nodes, each with one Docker member, survived SIGKILL, promotion, rejoin, failback and cold restart. Confirmed generation 4 and aborted duplicate-key transaction.
- 13:52 KST M39b. Replaced GCC timing with Clang 21.1.8 native -O3, full LTO and PGO. Verified merged counters and linker plugin settings, both training runs, 1/2/4 workers, ASan, UBSan and negative controls. Eleven paired rounds gave indexed 1,456,594 / 1,325,946 / 918,764 ops/s. Native SQL text 14,750 and parsed 21,879. Capture 18 maps to the CLI used by the comparison.
- 13:53 KST. Owner requests multithreaded generated SQL aiming at C parity. Reviewed Store snapshots, candidate indexing, native statement dispatch, mutation, typed predicates, TableConstraints and the original workload. The existing SQL replay only has sequential text and parsed modes. Table-local programs can retain within-table order and run independently on one consistent snapshot. No changes to application transaction ordering are inferred from arbitrary SQL.
- 13:56 KST M39c. The old replay rejected batch-4 and the API test initially failed to compile. The compiled worker trace showed 1000/851/900/2100 statements and all 2,551 reads and final tables matched in every trial. Eleven rounds with the Clang reference gave 13,325, 21,076 and 25,071 operations/s at 1/2/4 workers. The full debug suite passed 104 tests. Capture 19 records the release SQL fixture.
- 13:56 KST. M39c trace recorded 4,851 generic per-statement entries in addition to 4 native batch chains. Reviewed direct::scan, mutation::update, PreparedExpr::new, codegen::lookup_compiled and the shared kernel cache. Plan to move statement specialization ahead of worker launch and measure the cost on both sides of the timer.
- 13:59 KST. Prebinding test failed on missing method, then 105 default debug tests passed. Live release trace reduced generic command calls from 4,881 to 781 including 30 setup statements. The same release library passed 11 paired rounds and every frozen read and row comparison. Median 23,486 / 25,645 / 27,219 SQL batch operations per second. At four workers execution fell to 22.043 ms but preparation rose to 33.205 ms. Capture 20 maps to the resident loop.
- 13:59 KST. M39d improved worker execution but worsened one-off four-core time, requiring separate timing for binding, each table queue and publication. Keep the measured prebinding revision as a comparison.
- 14:00 KST. Removed timing probes. Profile work/resident/m39e/tables.log showed 10–12 ms on ORDER_LINE and roughly 3 ms publication on four workers. Arc snapshots clone all 10,000 order lines on first append even when no caller snapshot needs them. Inspect store/lookup.rs replace_rows and append_rows. New test must retain untouched row allocations on success and undo repeated updates plus appends on failure.
- 14:02 KST. The untouched-row test failed as expected. The guarded partition change passed all 106 default debug tests, interactive release replay and 11 paired rounds. Single/dual/quad SQL 27,061 / 33,928 / 39,914 operations/s. Four-worker Clang 951,241. Preparation 33.259 ms and execution 15.032 ms for four SQL workers. Capture 21 maps to the resident fixture.
