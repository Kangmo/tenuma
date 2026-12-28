# DESIGN.md — Oracle DBMS Rust clone architecture

From-scratch Rust reimplementation of an Oracle Database server (23ai-compatible SQL
surface), built by binary analysis of the reference binary
(`work/oracle-bin/dbms/opt/oracle/product/23ai/dbhomeFree/bin/oracle`, 522 MB,
sha256 of the free RPM `82ef77041a2dba635f11ed08d472f9d8ca8ad41d6e6fcd179445b152e857639c`).

## Layout

```
src/
  main.rs        CLI: -srvr/-l port/-d datadir/-h; starts server
  net.rs         TCP listener + TTC session exchange (greeting, login, query)
  ttc.rs         TTC packet layer: 13-byte header, CRC32, encode/read, greeting
  auth.rs        credential surface (DEFAULT_USERS: SYS/ORACLE, SYSTEM/SYSTEM, SCOTT/TIGER, ...)
  store.rs       from-scratch file store: db.json + journal.json, commit/rollback
  sql/
    ast.rs       Value, Expr, Statement, Column, ColTy, Table
    lexer.rs     SQL lexer -> Vec<Tok>
    parser.rs    recursive-descent -> Statement (DDL/DML, WHERE, ORDER BY, LIMIT, DUAL)
    mod.rs       exec_stmt, eval, truthy, RowCtx (two lifetimes for cols/vals)
```

## Design decisions

1. **No dependencies.** Pure std (no crates.io) so the build is genuinely from scratch;
   SQL parsing and storage are written by hand (lexer, parser, file store, CRC32).
2. **Data home.** `oracle -d <dir>`; persisted state at `<dir>/db.json` (+ `journal.json`
   before the first mutation of a transaction). Default `work/dbms-data`.
3. **TTC transport.** Self-consistent Oracle Net Services framing: length(2)+kind(1)+sid(4)+
   seq(4)+reserved(2)+payload+CRC32BE. Greeting on accept, LOGIN(0x01) auth, query(0x03)
   with results. Verified with `work/test_server.py` (`crc_ok: true` on every packet).
4. **SQL surface.** Lexer/parser/executor hand-written; mirrors the reference's observable
   surface: SQL/PL/SQL-visible DDL/DML, `WHERE`, `ORDER BY`, `LIMIT`, `COMMIT`/`ROLLBACK`,
   `SELECT 1 FROM DUAL`, error strings like `ORA-00942: table or view does not exist`.
5. **Auth.** Credential check against `DEFAULT_USERS` constants (SYS=ORACLE, SYSTEM=SYSTEM,
   SCOTT=TIGER, OE=OE, HR=HR, APPS=MANAGER); future milestone stores users in `db.json`.
6. **Error strings.** ORA-style codes surfaced for missing tables (`ORA-00942`), existing
   table (`ORA-00955`), privilege (`ORA-01031`), and closed session (`ORA-01017`-style on bad
   credentials).

## Verification

- `cargo test --release`: 4 tests (`crud_roundtrip`, `transaction_rollback`, `dual_select`,
  `encode_parse_roundtrip`) — create/insert/select/update/delete/commit/rollback/persist.
- Raw TTC client round-trip (`work/test_server.py`): greeting crc_ok, login→ACK, query→
  result packet with the SQL text echoed back.
- `sqlplus` wire interop not required (goal change 2026-12-28; M9
  checksum/ACCEPT findings retained as evidence in `oracle-rust-exp.md` #1).
