# Resident engine user paths

The CLI has usage and startup, a local SQL session (line input, results/errors, EOF), the existing TNS listener, and two benchmark programs.

- [x] TC-01 Usage, conflicting options, missing values, invalid node and policy.
- [x] TC-02 Default and explicit memory SQL, write/read, no database files, fresh process.
- [x] TC-03 Explicit data directory, restart and read.
- [x] TC-04 Begin, rollback, commit, named savepoints and metadata.
- [x] TC-05 Default, disabled, interleaved and bound placement, restricted CPUs, multi-node Linux.
- [x] TC-06 Server construction, users and client-first CONNECT.
- [x] TC-07 Batch insert, returning, uniqueness, sparse update and statement atomicity.
- [x] TC-08 Filter, ROWNUM, empty input, duplicates, NULLs, outer and compound joins.
- [x] TC-09 Adapted TPC-H and TPC-C workloads, verified counts and results.
- [x] TC-10 Many distinct SQL predicates and PL/SQL blocks, eviction while a statement holds compiled code.
- [x] TC-11 Docker one-node placement, allowed CPUs and memory, simultaneous independent SQL sessions, cross-node rejection and heap residency.
- [x] TC-12 HA service and client startup, STATUS, explicit and automatic transactions, savepoints, rollback, constraint failures, snapshot consistency, conflicting commits and disconnect.
- [x] TC-13 Primary kill during an open transaction, rejoin, failback, cold recovery, checksum fallback and refusal of unrecoverable data.
- [x] TC-14 Docker HA pair on distinct nodes, live SQL, SIGKILL, restart and cold recovery.
- [x] TC-15 Resident SQL allocation scaling, projection and streaming aggregate equivalence, large IN with NULL and mixed types, join payloads and indexed reads and writes through rollback, DDL and direct mutations.
- [x] TC-16 Single Docker member, SIGKILL during uncommitted insert, update and delete. Verify exact cold recovery and persistence of a subsequent commit.
- [x] M32. Compare all nine final tables and five warm query results for the local controls. Repeat for five rounds and check every operation succeeded.
- [x] M33. Native PL/SQL expressions and blocks, recursive routines, cursor restoration, exceptions without DML replay, numeric cap boundaries, shadowed variables and nested loops. Verify output and post-return trace.
- [x] M34. SQL DDL, DML, query, group and native operator tracing in one session.
- [x] M34. Zero WITH TIES, mutation loop traces, compound ordering, window and PRIOR input slots.
- [x] M35. Compare independent parameters on a shared kernel, two-argument ROUND, cache eviction and repeated predicate publication counts.
- [x] M36. Standalone same-host benchmark control. Reject a changed result cell or missing output, then check five verified paired rounds.
- [x] M37. Seed export and full JIT replay. Reject changed reads, rows, updates or missing operations.
- [x] M38. Compare C scans and indexed access in one and multiple threads on a shared dataset. Check each read and final table, plus invalid input and sanitizer runs.
- [x] M39a. Native resident projections and counts. Verify NULLs, independent parameters, schema rebinds, general native fallback, result equivalence and allocation reduction.
- [x] M39b. Require a Clang optimization record. Train, verify and measure the same C reference under LLVM full LTO and PGO.
- [x] M39c. Shared native SQL batches with 1/2/4 workers. Reject nonlocal statements, roll back on worker failure, retain table order, compare every output against the original driver.
- [x] M39d. Verify the prepared-site count, query and update parameter isolation, fallback, and indexed visibility after writes.
- [x] M39e. Retain untouched resident rows, undo repeated changes and appended rows across workers, respect live external snapshots.
- [x] M40a. Online backup while a transaction is open, no replacement, damaged replica, independent restore, typed metadata and cold recovery.
- [x] M39f. Parallel front end with odd partition sizes. Reject invalid input and worker limits. Verify ordered outputs and measure full latency.
- [x] M40b. Durable native batch CLI. Publish one generation, reject duplicate keys without partial commit, leave read-only generation unchanged, kill during explicit transaction and validate new primary.
- [x] M39g. Native dense filtered counts, lane boundaries, key and threshold changes, mutation, rollback, mixed values, selective lookups.
- [x] M39h. Bound resident ordering, NULL placement, first tied row, column ordinals, multiple keys, WITH TIES, mixed values and invalid keys.
- [x] M40c. Refuse excess sessions and batch threads, release capacity, roll back idle and rejected explicit work, reject invalid configuration before creating storage.
- [x] M39i. Bind repeated numeric SQL shapes per table. Verify isolated constants, typed exits, schema rebinding, independent seeded workloads and cold recovery.
