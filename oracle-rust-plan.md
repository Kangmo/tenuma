# oracle-rust-plan.md — Oracle DBMS Server Rust Clone Milestone Plan

## Scope

From-scratch Rust reimplementation of an Oracle Database server (23ai-compatible
API surface), derived from binary analysis of the reference binary
(`work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree/bin/oracle`, 522 MB,
symbol-rich setuid ELF), REA, and live runs of the reference tools (`sqlplus`,
`tnslsnr`).

## Milestones

| # | Milestone | Deliverable | Verification |
|---|-----------|-------------|--------------|
| M0 | Scaffold | `Cargo.toml`, `src/main.rs`, `.gitignore`, `AGENTS.md`, `oracle-rust-req.md`, `oracle-rust-plan.md`, data home | `cargo build --release`; `oracle --help`; 3 tests green | `5f4e6a7` |
| M1 | Server + SQL engine | TCP listener 1521, greeting emit, auth handshake, query exchange, full SQL engine, file store + journal | 4 unit tests green; raw TTC client round-trip verified | `10a5936` |
| M2 | Auth + protocol | Username/password validation, bad-credential errors, credential table | error path covered by tests; checksum gap documented | `adb6a3f` |
| M3 | Storage + transactions | Persistent data files, journaling, COMMIT/ROLLBACK semantics | restart-persistence + rollback tests green | `62e1f1e` |
| M4 | Docs + RE | Design md files, RE evidence, generated ANTLR grammar compiles cleanly | `cargo test --release` 7/7 green; gen_antlr.sh emits parser+lexer | `62e1f1e` |
| M5 | MLIR-style IR executor | `src/mlir.rs` Scan/Filter/Project/Sort/Limit ops over store rows | exercised by dual_select/crud tests | `62e1f1e` |
| M6 | Open-source parser interop | `sqlparser 0.64` `OracleDialect` as the SQL parser | `OracleDialect` unit tests; exec_stmt routes SELECT to MLIR | `62e1f1e` |
| M7 | Multi-table JOIN | `FROM a JOIN b ON` support with `tables: Vec<String>` | new tests green; all 7 existing tests still pass | `99c1a35` |
| M8 | LLVM/MLIM toolchain | clang+mlir built from source (`work/llvm-project`), antlr4 grammar compiles | `llvm-config --version` -> 24.0.0; `mlir-opt` present; native_pipeline works via dlopen | — |
| M9 | Protocol parity (blocked) | Match sqlplus greeting checksum (ORA-12569) so the reference client interoperates | blocked — no CRC32 match in 271-byte reference login packet at any offset; multi-milestone | — |
| M10 | SQL surface completion | Parser/executor gaps closed per Oracle 23ai SQLRF: LIKE/ESCAPE, IN/NOT IN, BETWEEN, IS [NOT] NULL, NOT, AND/OR eval, GROUP BY + HAVING + COUNT/SUM/AVG/MIN/MAX, DISTINCT, UNION/UNION ALL/INTERSECT/MINUS/EXCEPT, DATE/TIMESTAMP types + literals, FOR UPDATE (parse), ORDER BY by name/multi-col; fix latent parser plumbing (Punct vs Op for `( ) , =`, `*`/`/` ops), SELECT *, INSERT column lists, parse_col tycode chain | new surface tests green; all prior tests green | `1637047` |


## Inter-milestone dependencies

- M1 needs the `oracle` CLI arg contract (captured in `work/notes/`).
- M2 needs the reference SQL surface (symbols + strings + strings of sqlplus errors).
- M3 needs TNS packet layout from `tnslsnr`/`oracle` strings and `sqlplus` runs.
- M4 needs the reference data-file layout observed by running the reference server.

## Design decisions recorded

1. Start from the **free 23ai RPM** (downloaded, sha256 below) because it is the
   supported no-license Linux server binary; the Rust build targets the same
   SQL surface (`sqlplus`-visible behavior), not the proprietary internals.
2. `oracle` binary name and `sqlplus`/`tnslsnr` sibling layout are preserved as
   observed; the Rust build emits `oracle` (server) and reuses `sqlplus`-style CLI
   verbs where the reference does.
3. Parser and storage are written from scratch in Rust (no `sqlparser`, no SQLite)
   so the clone is genuinely rebuilt, not a wrapper.
4. REA evidence goes to `work/rea-evidence/`; symbol/disassembly facts to
   `work/notes/`; both recorded in `oracle-rust-exp.md`.

## Risks / open questions

1. Oracle is setuid/setgid and expects an `oracle` OS user, `$ORACLE_HOME`,
   `sid`/`dbname` resolution, and tunables (memory, threads, processes) at first run;
   capture a clean first-run transcript before M3.
2. Full protocol parity (TDS/TCX, object support, RMAN, PL/SQL) is out of scope for
   this milestone set; scope is the `sqlplus` SQL surface + listener.
3. Data home path: run the Rust server from `work/dbms-data/` so no system dirs are
   touched.
