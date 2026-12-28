# oracle-rust-req.md — Oracle DBMS Server Rust Clone Requirements

Status as of 2026-12-27 (HEAD `bc6a05a`, 56/56 `cargo test --release --lib`
tests green, M17a–f complete). This file states the requirements and the
current fulfilment state; the milestone history lives in
`oracle-rust-plan.md`, open defects in `oracle-rust-issues.md`, and the
mental-trace ledger in `oracle-rust-review.md`.

**Goal change (2026-12-28):** compatibility is sustained at the **SQL and
PL/SQL language level only**. Wire/protocol compatibility with `sqlplus`
(TNS/TCX) is dropped as a requirement; the M9 checksum/ACCEPT work stays
as evidence and local-transport support only. The acceptance ledgers are
`oracle-rust-sql-gaps.md` and `oracle-rust-plsql-gaps.md`.

## Target

Download the Linux binary of the **Oracle Database server** (DBMS) and use REA to
reverse engineer it; build an Oracle DBMS server binary from scratch in Rust.

- Reference artifact (downloaded): `work/oracle-bin/oracle-database-free-23ai-1.0-1.el9.x86_64.rpm`
  - sha256 of the RPM: `82ef77041a2dba635f11ed08d472f9d8ca8ad41d6e6fcd179445b152e857639c`
    (confirmed in `oracle-rust-exp.md`).
  - extracted home: `work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree/` (3.6 GB unpacked)
- Main server binary: `.../dbhomeFree/bin/oracle` — 522 MB, ELF64 x86-64 PIE, **setuid/setgid,
  not stripped** (full symtab available for RE), BuildID `3d90b8a991c51375b31312b0076afe5a841c6495`.
- Sibling server tools in the same home: `sqlplus`, `tnslsnr` (listener), `tnsping`.
- Version strings: Oracle Database 23ai, 23.1.0 / 23.7.0.0.0.

## Functional requirements (from ground truth of the reference server)

1. **Server modes / entry** — DONE (M0–M1). `oracle` with no args starts the
   server; `-srvr`/`-server` is explicit, `-l`/`--listen` sets the port
   (default 1521), `-d`/`--datadir` sets the data home, `-h`/`--help`
   prints usage.
2. **Listener / TNS** — DONE as local transport (M9); `sqlplus` wire
   compatibility explicitly NOT required (goal change 2026-12-28, issue I1
   withdrawn). The server speaks
   self-consistent TTC/TNS framing with both packet checksums solved
   (`nsck16`, `ce1a556`) and an `nsgetaddr`-shaped ACCEPT body, verified
   against a from-scratch raw client. (Real `sqlplus` fails at
   `ORA-12561` / `nsevSetNT`, but that is no longer a defect under the
   2026-12-28 goal.) The server is client-first: it waits for CONNECT and
   sends no unsolicited greeting.
3. **SQL surface** — DONE for the audited surface (M10–M11l, M17a–f).
   DDL (tables, indexes, views, sequences, synonyms, types, procedures),
   DML (INSERT/UPDATE/DELETE/MERGE, multi-row and multi-table forms),
   SELECT with joins (ON/USING/NATURAL), set operators, subqueries/CTEs,
   window functions, grouping sets/ROLLUP/CUBE, CONNECT BY, PIVOT/UNPIVOT,
   SAMPLE, LATERAL/TABLE(), limited MODEL, transactions, and a broad
   scalar/aggregate function set. Residual gaps and limitations are listed
   in `oracle-rust-sql-gaps.md` and `oracle-rust-issues.md`.
   Compatibility criterion (2026-12-28): SQL language compatibility per
   `oracle-rust-sql-gaps.md`, not wire interop with any client.
4. **Storage** — DONE (M3). Persistent file store (`db.json` + `journal.json`)
   under the data home, COMMIT/ROLLBACK with snapshot restore, restart
   persistence. No redo/control files and no B-tree: indexes are metadata
   only (issue I5).
5. **Auth** — DONE (M2). Credential table (`ORACLE_USERS` + `users_from`)
   with bad-credential error path covered by tests.
6. **Handshake** — SUPERSEDED (M9). No server greeting is emitted; the
   server waits for the client CONNECT and answers with a framed ACCEPT.
   See `oracle-rust-exp.md` "M9 wire format — CONFIRMED".
7. **CLI parity** — DONE for the flags above; error messages are ORA-style
   (`ORA-00942`, `ORA-00955`, `ORA-01031`, `ORA-00900`, …).
8. **PL/SQL** — DONE for the M12/M15/M16 subset (see `oracle-rust-plsql-gaps.md`):
   anonymous blocks, procedures/functions, cursors, exceptions, `CASE`,
   plus MLIR + x86-64 code generation for numeric blocks with interpreter
   fallback. Packages, records, collections, dynamic SQL, and persistent
   routines are deferred (issue I7).
9. **Code generation** — DONE (M13–M16). SQL and PL/SQL expressions share
   one MLIR lowering (`src/mlir.rs`); numeric/boolean expressions and
   numeric PL/SQL blocks compile to native x86-64 machine code
   (`src/codegen.rs`, `src/plsql_mir.rs`, `src/plsql_codegen.rs`) with
   interpreter fallback on anything uncompilable.
10. **Benchmarks** — DONE as teaching-clone harnesses (bench commits).
    TPC-H Q1/Q5/Q6/Q12/Q22 and TPC-C (5 transaction types, 600 runs) run
    end to end; results in `work/tpch/results.md` and
    `work/tpcc/results.md`. Queries are adapted (nested-loop joins,
    ISO-text dates, no PK/FK on fact tables) — see those files and the
    handoff doc before quoting numbers externally.

## Non-goals (explicit)

- Wire/protocol compatibility with `sqlplus`, JDBC, or ODBC clients
  (TNS/TCX parity) — dropped 2026-12-28; local TTC framing is retained
  only for the project's own raw client. RMAN; parallel execution;
  multi-user concurrency and row locking (`FOR UPDATE` is a parsed
  no-op by design); persistent PL/SQL packages/routines.
- Byte-level compatibility with the reference data-file formats.

## Design decisions

1. Binary named `oracle` (Cargo package `oracle-rust`), source in `src/`, scratch/build
   in `work/`. Data directory `work/dbms-data/` for the Rust server's own storage.
2. No reference-source copying: all behavior derived from REA + symbol/disassembly
   analysis + live runs; version strings observed from the reference.
3. Lexer, parser, executor, and file store are hand-written in Rust
   (`src/sql/`, `src/store.rs`) — no `sqlparser` in the execution path
   (it is used by one `mlir.rs` test only); dependencies are `libc`,
   `sqlparser` 0.64, and `regex` (REGEXP_* functions).
4. SQL and PL/SQL share one expression MLIR; codegen is
   best-effort with exact interpreter fallback, never a stub.
5. REA evidence goes to `work/rea-evidence/`; symbol/disassembly facts to
   `work/notes/`; both recorded in `oracle-rust-exp.md`.
6. Docs use the actual project subject as filename prefix: `oracle-rust-*`
   (see `AGENTS.md` rule 10). Never the literal words `subject` or `ooo`.

## Verification

- `cargo test --release --lib`: 56/56 green (2026-12-27).
- Raw TTC client round-trip (`work/test_server.py`): login → ACK, query →
  result packet.
- TPC-H (5 queries) and TPC-C (600 transactions) harnesses: all ok,
  see `work/tpch/results.md` / `work/tpcc/results.md`.
- Compatibility target: SQL and PL/SQL language surface
  (`oracle-rust-sql-gaps.md`, `oracle-rust-plsql-gaps.md`).
  `sqlplus` wire interop is not required (goal change 2026-12-28).

## 2026-12-27 owner priority — resident SQL and NUMA
- Run the working set in RAM with no database file operations or serialization on the memory path. Retain explicit persistent mode, typed rollback, savepoints and existing SQL/PLSQL behavior.
- Apply NUMA placement before loading data. Respect allowed CPUs and memory nodes, work on single-node systems, expose actual policy and failures, and exercise the same path in both benchmarks.
- Optimize the observed write, scan and equality join costs and compare the same deterministic workloads before and after. Do not assume network interoperability or multi-user isolation.
- Keep the SQL expression code cache bounded during repeated statements with changing literals. Retain compiled execution and interpreter fallback.
- Owner requires Docker verification with exactly one NUMA memory node per container.

## 2026-12-27 owner priority — redundant service
- Maintain resident copies on separate NUMA nodes. Fence writers, promote automatically on primary death, allow rejoin and recover committed data after killing the containers. Exercise actual Docker SIGKILL with one distinct node per container.
- Provide atomic, consistent, isolated and durable SQL transactions in the redundant service. Keep the original zero-disk volatile mode explicit in documentation.

## 2026-12-27 owner priority — redesign resident SQL
- Design execution around resident data and remeasure both existing workloads without changing their SQL or generated inputs. Preserve results, snapshot isolation, rollback and HA recovery.

## 2026-12-27 owner priority — single-node crash recovery
- Kill the only database process with committed and unfinished work. Verify a cold restart preserves the committed state and rolls back unfinished changes with no standby.

## 2026-12-27 owner priorities — M32 and M33
- Compare throughput with leading in-memory vendors and identify differences in scale, workload, durability and units.
- Generate native machine code for PL/SQL, including nonnumeric blocks and stored routines. Remove procedural tree execution and fallback on failure. Continue tracking Oracle feature gaps.
- Owner extended mandatory JIT execution to all SQL. No tree walker or opcode interpreter is allowed for either language.

## 2026-12-27 owner priority — C reference and production readiness
- Compare execution of the current TPC-C workload against a hand-coded multithreaded C program on the same data. Optimize the C program, apply lessons from it to generated SQL execution and compare again. The owner explicitly requests C for this benchmark.
- Continue Oracle compatibility work and make the product production ready. Keep the native-only execution contract and the existing durability and NUMA recovery checks.
- The owner requires LLVM Clang with full compiler optimization for the hand-coded C program.
- Target hand-written C throughput with SQL-generated assembly running on multiple threads, preserving the shared dataset and all results.
- Profile per-row expenses including system calls, allocation, copying, lookup, constraint checks, synchronization and formatting. Separate setup from execution on the verified workload.
- Compare hand-coded C execution only with execution of already prepared SQL. Complete parsing, binding and native compilation before starting the execution clock. Show preparation separately.
- Investigate reusable SQL reply buffers, avoiding repeated allocation and release, bulk clearing, and intermediate row copies between scans and SELECT projection. Evaluate field lengths or NULL flags for typed results. Measure the complete prepared execution interval and preserve all visible output, including SQL NULL and stable ordering.
- After result-buffer reuse, investigate cache-aware memory access and reduce synchronization overhead. Evaluate memory fences and atomic operations where a proved ownership and publication protocol can replace expensive mutex operations safely.
- Evaluate grouping per-column flags at the start of each row to minimize reset writes. Consider one typed row and column representation shared by necessary intermediate operators and the final result set.
- Reuse intermediate results by reference without copying their payload. Use scatter/gather I/O to communicate discontiguous buffers without an application-side concatenation copy.
- Check kernel receive code and whether network hardware can place scattered payload buffers directly into application memory without an intervening socket payload copy.
- Investigate reducing copies on the local Unix socket path as well as the hardware receive path.
- Evaluate shared memory between the SQL server process and its client to reduce copying of local payloads.
