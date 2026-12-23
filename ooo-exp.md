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
| 1 | TTC greeting checksum (ORA-12569 vs sqlplus) | root cause found via zword RE (below) — fix direction: drop the unsolicited greeting, speak real TNS framing |
| 2 | REA needs Node ≥24.22.1 | mitigated (work/node v24.24.0); superseded by zword (below) |
| 3 | Reference server not runnable (no oracle user) | open — evidence via artifacts |
| 4 | auth hardcoded vs store users | resolved in M2 (ORACLE_USERS table + users_from) |
| 5 | extract_sql heuristic truncation | open, documented |
| 6 | Parser SQL surface gaps | resolved in M10 (1637047) — 16/16 tests green |

## M9 RE evidence — zword decompiles of the reference binaries (2026-12-23)

Tool: zword 0.2.4 built from source (`work/zword`, gitignored; first build
OOM-killed in the Hermes worker cgroup, rebuilt under `systemd-run --user`
with `-j 4`). Evidence JSONs in `work/rea-evidence/zword_*.json`.
binary_id oracle server: `6f0ae247cb6f9cf622ea67af2edeadebf259683146f33d0c8f59b7eba89cd410`;
binary_id libclntsh.so.23.1: `4cf43081252ba85fabd36b906007e6e93a8e4328c186b5c5f18c7223c499e392`.

Decompiled to completion:

- **nsdwrite** (oracle): thin wrapper — negative length → `nserrbd(0x43,0x30f4,0x30fb)`;
  else `nssend(conn,1,buf,&len,2)`.
- **nssend** (oracle): dispatcher — validates handle/connection/transport
  pointers; mode flag at conn field_318[0x178]&0x3000; tail-calls the
  transport send function pointer (field_550), or via `nsvswitchmode` first;
  failure → `nserrbd(0x43,0x3121)`.
- **nsdread** (libclntsh): thin wrapper — negative length → `nserrbd(0x44,...)`;
  `nsrecv(conn,&status,buf,&len,0)`; status must be 1 else
  `nserrbd(0x44,0x30f4,0x3149)`; returns bytes read. Checksum validation is
  deeper, in the nsrecv/transport layer.
- **nsrecv** (libclntsh): receive-side dispatcher, mirror of nssend —
  validates handle/conn/transport pointers (field_318 mode word, field_548
  transport recv fn — vs field_550 on the send side); mode flag
  field_318[0x178]&0x3000 selects a direct tail-call to the transport recv
  pointer or an `nsvswitchmode` detour first; failure →
  `nserrbd(0x44,0x3121)`. Packet checksum validation therefore lives behind
  the transport vtable pointers installed at connection setup, not in the
  nsd*/nss* wrappers.
- **nsdhFillHeader / nsdhGetHeader** (both binaries): table-driven handoff
  header — field-offset table at conn+0x88 (entries 0x50,0x54,0x58,0x5c,0x60,
  0x64); 16-bit fields written/read at +2/+4, 32-bit at +6/+0xa, bytes at
  0xe/0xf, flag byte at table[0x50]+0x10; missing table → error 0x30f3.
  This is the NS dedicated-handoff framing (listener↔dedicated server),
  not the client-facing TTC header.
- **hottcs_Send** (oracle): TTC interface wrapper → `nioqsn` or vtable
  function pointer; error map: 0xc27 passes through, else 0x6fa3.

Negative evidence:

- zlib `crc32` (0x8028f60) callers = deflate/deflateResetKeep/fill_window/
  read_buf only → the TNS packet checksum does NOT go through that symbol.
- `search-bytes` for "ORA-12569" (4f 52 41 2d 31 32 35 36 39): 0 hits,
  status complete, in BOTH the oracle server binary and libclntsh.so.23.1 →
  the error text is catalog-based: `network/mesg/tnsi.msb` (with tnsiw.msb,
  niqi.msb) holds "TNS: packet checksum error" (message 12569).

Protocol implications for M9 (capture + decompiles together):

1. The captured sqlplus CONNECT (271 B) starts `010f` (length BE = 271)
   `0000` (checksum = 0 — checksumming not in use in this flow). The earlier
   brute-force (issue #1) swept the login packet for a CRC32 match, but its
   checksum field is 0000 — there was nothing to match; that search targeted
   the wrong quantity.
2. Oracle Net is client-first: the server sends NO unsolicited greeting.
   Our clone's "greeting on accept" is itself a protocol violation — sqlplus
   tries to parse it as a TNS packet and raises ORA-12569.
3. Fix direction: wait for the client CONNECT; parse TNS framing
   (length(2 BE), checksum(2; 0 = none), header); reply with a properly
   framed ACCEPT/REFUSE. A checksum algorithm is only needed if negotiated.

Symbol map: the NS/NIO/TTC families exist in both binaries (nsd*, nssend,
nsrecv, nioq*, hottc*, nsdh*, nserrbd, nsvswitchmode, nlifigbl).

Canonical output repo (Larry directive 2026-12-23): `$HOME/projs/oracle-zword-output`
(commit `b42c816`) — `csrc/*.c` holds the zword `--emit-c` exports of the 14
M9-chain functions (11 server `ora_*`, 3 libclntsh `clnt_*`), with
provenance README (binary_ids, BuildIDs, caveats). Indexed in
codebase-memory as project `home-kmkim-projs-oracle-zword-output`; query it
with search_code/trace_path like any source project. Working copies remain
in `work/rea-evidence/csrc/` (gitignored).

## Graphify knowledge graphs (Larry directive 2026-12-23)

Tool: PyPI `graphifyy` 0.9.132 (pip install approved by Larry), installed
into the project-local venv `work/graphify/.venv` (nothing in
`~/.local/bin`). Code graphs build with `graphify update .` — local
tree-sitter AST, no LLM, respects .gitignore.

- oracle-rust → `graphify-out/` here: 336 nodes, 721 edges, 23 communities.
- `~/projs/oracle-zword-output` → its own `graphify-out/`: 36 nodes, 71
  edges, 6 communities (the zword C exports).
- Both `graphify-out/` dirs are gitignored (regenerable; commits
  `d07ac85` / `24da3a8`). Interactive viz: `graphify-out/graph.html`;
  query via `graphify explain|path|section` against `graphify-out/graph.json`.
- Verified queries: `path handle_conn greeting_packet` → 1-hop calls edge
  (the M9 unsolicited-greeting violation, in our code); `explain
  execute_select` → exec_stmt→execute_select→select_rows/format_result
  (the M10 executor chain). The zword-output graph disambiguates
  `csrc/ora_nssend.c::nssend` vs `csrc/clnt_nssend.c::nssend` by path::symbol.
