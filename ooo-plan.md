# ooo-plan.md — Oracle DBMS Server Rust Clone Milestone Plan

## Scope

From-scratch Rust reimplementation of an Oracle Database server (23ai-compatible
API surface), derived from binary analysis of the reference binary
(`work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree/bin/oracle`, 522 MB,
symbol-rich setuid ELF), REA, and live runs of the reference tools (`sqlplus`,
`tnslsnr`).

## Milestones

| # | Milestone | Deliverable | Verification |
|---|-----------|-------------|--------------|
| M0 | Scaffold | `Cargo.toml`, `src/main.rs`, `.gitignore`, `AGENTS.md`, `ooo-req.md`, `ooo-plan.md`, data home | `cargo build --release`; `oracle` binary runs |
| M1 | Server skeleton | TCP listener on 1521, greeting emit, `oracle` CLI (start/listener), signals | `ss -tlnp` shows :1521; `sqlplus` handshake reaches greeting |
| M2 | SQL engine | From-scratch lexer/parser (`src/sql/`), executor over file store (`src/store/`) | `sqlplus` `CREATE TABLE`/`INSERT`/`SELECT` round-trip; unit tests |
| M3 | Auth + protocol | TNS greeting, username/password validation, bad-credential errors | `sqlplus bad/creds` → ORA-01017-style error; listener stays up |
| M4 | Storage + transactions | Persistent data files, COMMIT/ROLLBACK semantics | Restart server, data survives; rollback on close |
| M5 | Docs | Design md files + captures | `cargo test` green; `history.md` entries |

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
   `work/notes/`; both recorded in `ooo-exp.md`.

## Risks / open questions

1. Oracle is setuid/setgid and expects an `oracle` OS user, `$ORACLE_HOME`,
   `sid`/`dbname` resolution, and tunables (memory, threads, processes) at first run;
   capture a clean first-run transcript before M3.
2. Full protocol parity (TDS/TCX, object support, RMAN, PL/SQL) is out of scope for
   this milestone set; scope is the `sqlplus` SQL surface + listener.
3. Data home path: run the Rust server from `work/dbms-data/` so no system dirs are
   touched.
