# ooo-exp.md — Experience, pitfalls and known issues (Oracle DBMS Rust clone)

## What worked (observed)

- The free **Oracle Database 23ai RPM** (`oracle-database-free-23ai-1.0-1.el9.x86_64.rpm`,
  sha256 `82ef77041a2dba635f11ed08d472f9d8ca8ad41d6e6fcd179445b152e857639c`) extracts with
  `rpm2cpio | cpio`; the main server binary `bin/oracle` is 522 MB, **not stripped** (full
  symtab) — so `nm`/`objdump` give real symbol tables, unlike the earlier Rustlens target
  which was stripped.
- A from-scratch TTC transport works end to end against a from-scratch client:
  greeting (crc_ok verified), login packet → ACK, query packet → result packet, with
  standard CRC32 checksums (verified in `test_server.py`).
- The from-scratch SQL engine passes: CREATE/DROP TABLE, INSERT, SELECT with WHERE/ORDER BY/LIMIT,
  UPDATE, DELETE, COMMIT, ROLLBACK (snapshot restore), and persistence across a fresh process
  (file store + journal).
- REA runs (Node 24.24.0 in `work/node`) and `rea inspect-artifact` returns file-level
  observations; `rea doctor` lists client integrations. REA needs Node ≥24.22.1 (system has
  24.14.0) and a native decompiler (Ghidra/IDA/Hopper) for deep native analysis — neither is
  installed, so deep function-level RE of the Oracle binary is blocked in this environment.

## Pitfalls / limitations (known issues)

1. **TTC checksum gap (ORA-12569).** sqlplus rejects the server greeting with
   `ORA-12569: TNS:packet checksum failure`. I reverse-swept every 4-byte window of the
   captured reference login packet (271 bytes) for a standard CRC32/CRC32C match over any
   contiguous coverage — no match, so the greeting/checksum layout is not yet reproduced.
   Workaround for now: the server speaks a self-consistent TTC (my client accepts it); full
   sqlplus interop is a multi-milestone gap. Recorded in `work/notes/` and
   `work/rea-evidence/`.
2. **REA Node version.** System Node 24.14.0 is below REA's requirement (24.22.1+). Downloaded
   Node v24.24.0 into `work/node` (gitignored) and used it only for REA's file-level
   inspection; the clone does not depend on Node.
3. **Reference server cannot run here.** `useradd`/`sudo` need a password/root, and the
   setuid `oracle` binary exits silently without an `oracle` OS user, `$ORACLE_BASE`, and
   `oraagent`. Ground truth comes from the extracted binaries, strings, and sqlplus packet
   captures instead.
4. **Hardcoded auth.** `auth::check` compares against `DEFAULT_USERS` (SYS/ORACLE etc.) rather
   than querying the store; a future milestone should store users in `db.json` and check there.
5. **`extract_sql` heuristic.** It locates the first SQL keyword in a packet and cuts at a
   separator; multi-statement or unusual packet layouts may truncate. Verified working for
   `SELECT 1 AS x FROM DUAL` and simple DDL/DML via the raw client.
6. **Parser gaps.** No `GROUP BY`, `HAVING`, `IN`, `LIKE`, `JOIN`, `UNION`, `DATE`/`TIMESTAMP`
   types, or `SELECT … FOR UPDATE`; PL/SQL blocks and RMAN are out of scope for this set.
7. **`store::parse_db`** uses a hand-written scanner (no serde) — validated round-trip but
   not fuzz-tested against nested/escaping content.

## Issues ledger (ooo-issues.md cross-reference)

| # | Issue | Status |
|---|-------|--------|
| 1 | TTC greeting checksum (ORA-12569 vs sqlplus) | open — multi-milestone |
| 2 | REA needs Node ≥24.22.1 | mitigated (work/node v24.24.0) |
| 3 | Reference server not runnable (no oracle user) | open — evidence via artifacts |
| 4 | auth hardcoded vs store users | open |
| 5 | extract_sql heuristic truncation | open, documented |
| 6 | Parser SQL surface gaps | open (documented) |
