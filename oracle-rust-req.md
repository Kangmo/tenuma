# oracle-rust-req.md — Oracle DBMS Server Rust Clone Requirements

## Target

Download the Linux binary of the **Oracle Database server** (DBMS) and use REA to
reverse engineer it; build an Oracle DBMS server binary from scratch in Rust.

- Reference artifact (downloaded): `work/oracle-bin/oracle-database-free-23ai-1.0-1.el9.x86_64.rpm`
  - sha256 of the RPM: verify on next pass (record below)
  - extracted home: `work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree/` (3.6 GB unpacked)
- Main server binary: `.../dbhomeFree/bin/oracle` — 522 MB, ELF64 x86-64 PIE, **setuid/setgid,
  not stripped** (full symtab available for RE), BuildID `3d90b8a991c51375b31312b0076afe5a841c6495`.
- Sibling server tools in the same home: `sqlplus`, `tnslsnr` (listener), `tnsping`.
- Version strings: Oracle Database 23ai, 23.1.0 / 23.7.0.0.0.

## Functional requirements (from ground truth of the reference server)

1. **Server modes / entry**: `oracle` is the database server binary (it also acts as a
   client-side dispatcher). Running it starts the DBMS in server mode (`-srvr`? verify).
   Accept: optional flags for data home, listener port (default 1521), memory limits.
2. **Listener**: `tnslsnr` listens on TCP (default 1521) and speaks the Oracle
   Net Services protocol (TNS) to clients (sqlplus/JDBC/ODBC).
3. **SQL surface**: parse and execute common SQL (DDL: CREATE/DROP TABLE, INDEX,
   DATABASE; DML: INSERT/UPDATE/DELETE/SELECT; DML with WHERE; functions; transactions).
4. **Storage**: persistent server-side data (data files, control files, redo) under the
   data home; initialize a new database on first start (single-instance).
5. **Auth**: client authentication (TNS/authentication) — accept and validate
   username/password; error path for bad credentials.
6. **Greeting**: emit the Oracle server greeting/protocol handshake bytes clients expect,
   then respond to simple query packets.
7. **CLI parity**: `oracle` invoked with no args starts the server; `--help`/`-h` prints
   usage; error messages match observed behavior (recorded in `work/notes/`).

## Design decisions

1. Binary named `oracle` (Cargo package `oracle-rust`), source in `src/`, scratch/build
   in `work/`. Data directory `work/dbms-data/` for the Rust server's own storage.
2. No reference-source copying: all behavior derived from REA + symbol/disassembly
   analysis + live runs; version strings observed from the reference.
3. TNS protocol implemented for the greeting/query subset; full protocol parity is
   multi-milestone.
4. SQL parser written from scratch in `src/sql/` (lexer + recursive-descent parser) to
   keep the build dependency-free beyond `crossterm` (TUI/console) if any; storage is
   a from-scratch file store (`src/store/`), not SQLite.
5. Parallel to the Rust build: use REA (and objdump/nm on the symbol-rich binary) to
   extract protocol constants, error strings, and structural facts into `work/notes/`
   and `work/rea-evidence/`.

## Verification

- `oracle` starts a listener on 1521 (capture with `ss`/`ss -tlnp` or `ss` in tmux).
- `sqlplus` client connects, issues `SELECT 1 FROM DUAL`, gets a response.
- Design docs written per milestone; `history.md` appended at each commit.
- `work/shots/` captures (listener TCP, sqlplus exchange, error paths).
