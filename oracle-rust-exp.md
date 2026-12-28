# oracle-rust-exp.md — Experience, pitfalls and known issues (Oracle DBMS Rust clone)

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

## Issues ledger (oracle-rust-issues.md cross-reference)

| # | Issue | Status |
|---|-------|--------|
| 1 | TTC greeting checksum (ORA-12569 vs sqlplus) | root cause found via zword RE (below); superseded by goal change 2026-12-28 — `sqlplus` wire interop no longer required, evidence retained |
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

### M9 wire format — CONFIRMED 2026-12-23 (nsprecv parse + capture + nsdwrite)

TNS packet header, 8 bytes, every field primary-source confirmed:

| Offset | Field | Capture (CONNECT, 271 B) | Evidence |
|--------|-------|--------------------------|----------|
| 0-1 | total length, BE u16 (incl. header) | 0x010f = 271 | nsprecv: `bswap32(u32@0) >> 16` |
| 2-3 | checksum, BE u16 (0 = none) | 0x0000 | nsprecv: `bswap32(u16@2) >> 16` |
| 4 | packet type (u8) | 0x01 = CONNECT | nsprecv byte@4; nsdwrite transport type=1 |
| 5 | flags (u8) | 0x00 (bit 0x20 meaningful) | nsprecv byte@5 (`& 0x20`) |
| 6-7 | reserved/ext, BE u16 | 0x0000 | nsprecv: `bswap32(u16@6) >> 16` |
| 8+ | body | `(DESCRIPTION=(CONNECT_DATA=(SERVICE_NAME=orcldb)...` | capture |

Server flow (nsaccept @0x7560390, 1768 lines): nsprecv (receive request;
connection state must be 0xe at conn_buf+0x1d0) → nssndrsp(conn,
payload{len@field_0, ptr@field_10}, 9, 0x50) → nsctl_sndctlpkt(conn, 9) →
nsnaconn → nsvecini. nssndrsp copies the caller-assembled payload and calls
nssend(conn, 9, payload, &len, 0) — the wire header is written BELOW nssend
(transport), never in the NS layer (no bswaps/u16 stores in nsaccept,
nssndrsp, nsrcvreq, nsdwrite). nssndrsp gates on state == 2 at +0x1d0;
NS-level type 0x52 (rcx) carries a 0x1400 size limit; type stored at conn+0x5c.

Transport layer: nssend tail-calls the field_550 pointer, nsrecv the field_548
pointer (both on the conn context at *(conn+8); mode word field_318[0x178] &
0x3000). nioqsn RULED OUT as header writer (3202 emitted lines: zero bswaps,
zero small-offset stores, zero socket calls). Transport identity still open —
candidates: nsbsend/nsbrecv (0x18953380/0x18954eb0), nsdsend/nsdrecv
(0x1760e5f0/0x76c5ff0), nsc2drv.

Closed dead ends: ACCEPT/AUTO_CONVERT rodata (0x1b32c530) = KCC debug/state
naming (sole consumer kcc_upgrade → kccugg; pointers → kccdebug_pointer_cr
type-code switch), NOT wire packet types. TtcInterfaceVector (0x1a525160) =
8 TTC ops at stride 16 (odd slots NULL): Send/Receive/Wait/Break/Test/
ResetSync/Disconnect/Flush (hottcs_Send … hottcf_Flush). tnslsnr is thin
(1.39 MB, 422 symbols); its wire code lives in linked libclntsh.so.23.1 +
libclntshcore.so.23.1. nsrcvreq (server request receiver) requires state 0xe
and nsrecv out-byte == 8 (else error 0x3116); client nsdread requires
out-byte == 1 (else 0x3149).

zword coverage investigation (Larry's "too few nodes" question): nm ground
truth = 303,854 function symbols in bin/oracle; `function-coverage` =
99.9997% of file-backed executable bytes attributed to function extents
(395,881,369 / 395,882,514; 1,145 unattributed). Index build SKIPPED the ELF
symbol table (8 MiB/table read budget exceeded) → only 120 KB declared extents
vs 395.76 MB control-flow-inferred; targeted name queries still resolve
on-demand, but a full sweep would emit mostly inferred/unnamed boundaries.
Small output repo = scope (14 targeted functions), not zword failure.

M9 remaining unknowns: (1) transport function identity (socket-level header
write/read + type-byte mapping), (2) ACCEPT response wire type constant
(transport type=9 via nssndrsp is the leading candidate; NS-level 0x50) and
the minimal body sqlplus accepts, (3) nsaccept callers = the payload
assembler (callers query running).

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

## M9 ACCEPT — checksum + response-body findings (2026-12-23, continued)

**Solved: the TNS header checksums.** `nsck16` (client libclntsh, disassembled
0x2290dd0) is a one's-complement sum over little-endian 16-bit words with
carry folding, returned inverted. Two fields carry it:

- `[6:8]` — checksum over the 8-byte header only (computed with `[6:8]`
  zeroed). Verified by the client in `nsprecv`/`nsprcvs` (gated by a context
  flag bit or a nonzero `[6:8]`).
- `[2:4]` — checksum over the WHOLE packet (written by `nspsend` when context
  flag 0x10 is set; computed with `[2:4]` and `[6:8]` zeroed).

Order matters: `[2:4]` first, then `[6:8]` computed over the header WITH
`[2:4]` already set (nspsend order). Proof: with `[2:4]` written but `[6:8]`
computed before it, sqlplus moved from ORA-12561 to ORA-12569 (packet
checksum failure); fixing the order returned it to 12561 — i.e. both
checksums now pass. `encode_tns_packet` implements both; tests verify each.

**Solved: response type and body shape.** `nsaccept` → `nssndrsp(payload, 9,
0x50)` → `nssend` type 9; body built by `nsgetaddr` = `ntacaddr2bnd`
descriptor pair `(ADDRESS=(NTAC_TEMP=<value>))` + `snprintf` format
`0x1c0035c0`: `(REMOTE_IP=%s)(REMOTE_PORT=%s)(REMOTE_VCN=0x%lx)` (VCN
hardcoded 0). Type scan (97 types): valid class `{3,6,7,8,9,A,C,D,E}` →
ORA-12561, `{0,1,2,4,5,10,20,50,52,...}` → ORA-12592 (bad packet), `0x0B`
→ client retransmits CONNECT (retry loop), `0x0F` → ORA-12577 (nsrecv
switch-mode failure, 0x3121). Flags: only bit 0x20 (and 0xff) change the
error to 12592; flags 0 is correct.

**Remaining blocker: `nsevSetNT` next-event failure.** With type 9, flags 0,
both checksums, and every body form tried (descriptor, ADDRESS pair,
prefixes, pads, early-response), sqlplus still fails with ORA-12561 at
`nsfull_pkt_rcv`'s `nsevSetNT` call (gated on context flag words
`v1[0x12c]`/`v1[0x12f]`; `nsevSetNT` fails on null `rsi->field_8` /
`*(field_8+0x318)` / `field_80`). The receive layer never parses the body
(no snlin/ntac/nln calls in `nscon`/`nsprecv`/`nsprcvs`), so the failure is
client event state set during CONNECT processing — not a packet byte we
control. Next step: trace which CONNECT-processing path sets
`field_80`/`field_8` for the response handler, or find the pre-ACCEPT
interaction the client expects. Live `oracle -srvr` capture is a dead end
(no DB instance configured; `-srvr` exits silently).

## 2026-12-27 M24
- Four db.json truncations in a three-action rollback probe → mutate and commit both saved, begin always encoded all tables → separate SQL statement completion from explicit typed snapshots → trace file operations and check retained metadata as well as row counts.
- The historical raw-client script waits for a greeting → the current M9 listener removed this wire format → test CONNECT on loopback, use --sql for real statements → check the current dispatch path before trusting historical handoff claims.
- The first disposable guest exited at init → BusyBox rejected a relative applet installation path → use /bin/busybox before mounting /proc and /sys → validate boot output before interpreting NUMA results.

## 2026-12-27 M25a
- A 3×4 NATURAL join yielded 12 rows and USING (id,k) could compare R.ID with R.ID → parser trace showed an alias swallowing NATURAL and tables.last() already naming the RHS → reserve NATURAL and identify the preceding table. Check exact row pairs rather than presence of labels.
- Empty join or SAMPLE 0 yielded the primary table → Scan treated an empty materialized input as a missing one → pass the existing Seed operation. NULL pairs joined through text rendering → reject NULL keys before comparing.
- Borrowed textual lookup failed lifetime checking → a probe can live less long than the index → tie the result to both borrows. Keep probe keys borrowed.

## 2026-12-27 M25b
- Every buffer address changed after one sparse UPDATE → the executor cloned the target and replacement rows → stage only changed rows and validate against the staged view → check unaffected storage identity and late uniqueness failures.
- Batch loads copied the entire table for each candidate → validation requested a materialized slice → pass a cloneable borrowed iterator over committed and staged rows, then move new rows into the table → preserve statement atomicity without data copies.
- Simple predicates looked up generated code and allocated scratch space for every row → reuse Prepared with a cleared numeric frame and a lowered interpreter fallback per scan → exercise numeric, NULL and text in the same operator.

## 2026-12-27 M26
- One private executable page per distinct predicate or block, including unused old statements → both generators intentionally leaked mappings and kept permanent string-keyed entries → consolidate allocation in jit_cache.rs, evict FIFO by mapping size, hold each running entry with Arc → check anonymous executable bytes as well as SQL results and test calls after eviction.

## 2026-12-27 M27
- Explicit set_mempolicy failed in default Docker → seccomp restricts it → set matching CPU and single memory-node cgroups and leave auto enabled. Verify the process masks and actual pages.
- First minimal guest missed libgcc_s during staging → the pipeline hid the loader failure because the first image already had the library → check the loader directly, include its dependencies in the guest and retest with only BusyBox in the image.

## 2026-12-27 M28
- The original server rejected --ha and the legacy store could not preserve an atomic multi-table change or its full catalog across SIGKILL. Added a separately selected service with typed, checksummed replicas and one synced publication point. Validate both interruption before publication and recovery after acknowledgement.
- A standby can skip more than one publication. A slot number alone can denote a later table after two changes. Carry the writing generation in every table descriptor and hold the publication lock through a refresh.
- The expression evaluator keeps sequences and the parser keeps routine names in thread-local state. New clients and promoted members otherwise lose them. Restore from the transaction snapshot and persist alongside the catalog. Check sequence rollback to a savepoint, promotion and cold restart.
- A scratch fixture made with the initial development layout failed closed on the new table-generation descriptor. Preserved the prototype separately and regenerated the fixture with the release binary. Do not mix snapshot layouts. Future incompatible changes need a new format tag or migration.

## 2026-12-27 M29
- This physical machine exposes only node 0. Reusing it for both containers would invalidate the distinct-node test. Kept the host placement check and ran the two-container test inside a two-node virtual Linux machine. Confirmed both guest process masks and generation numbers. This demonstrates container recovery, with no physical two-socket performance claim.

## 2026-12-27 M30
- Kernel profiling refused task-clock. Used an isolated allocation-counting runner for diagnosis and compared uninstrumented binaries on one CPU. Allocation traffic measures cumulative bytes requested, separate from peak resident memory.
- Q22 requested 90 MB despite a small customer table. Every input row rebuilt a frame containing the full subquery result. Hash constant numeric lists once, check exact matches inside a bucket and preserve UNKNOWN when NULL is present.
- The 512-row payload regression still requested 4209260 bytes for a text range after scan fusion. The interpreter cloned the text value on load and on comparison. Bind simple comparisons to borrowed operands and avoid propagating them through sampling, outer joins or expressions using scan positions.
- A cache attached only to a fresh Store disappears at each HA autocommit. Pass the client's weak lookup state to its next transaction, and check Arc identity before every probe so a different writer's changes cannot be hidden.

## 2026-12-27 M31
- Interactive terminal echoed SQL without replies. The read-only observer saw generation 1 and ps showed both timeout and its SQL client stopped in a different terminal process group. Use timeout --foreground for a TTY. The automated check uses a FIFO and waits for the writer's exact private results before sending SIGKILL.

## M32
The same-DDL SQLite rate was lower, but the local engine builds automatic lookups. Adding explicit SQLite secondary indexes reversed the result. Report both controls and distinguish vendor metrics.

## M33
- A shared counter and an implicit fallthrough to the wrong basic block broke nested FOR. Native status handling exposed both. Emit explicit edges and one resettable counter per loop. Restore shadowed cursor bindings on all block exits. See plsql-exp.md.
- Rebuilding Expr literals for every builtin would keep a dependency on the old evaluation API. Pass the computed slice straight into scalar_builtin. Keep sequence names as metadata.

## M34
- Both 4096-statement retention tests found one page over budget. Each new statement site owns a page in addition to the numeric cache. Budget for all owners, release cache locks before calls and keep the existing process-level regression bound.
- The first ordered FETCH WITH TIES at limit zero panicked on subtraction. Skip cutoff access when the result is empty. The original CLI fixture now returns zero rows.
- Rewriting a window or PRIOR syntax node for each candidate forces repeated lowering. Bind the projection or condition once and provide values in typed slots. Include the parent path when checking for cycles.

## M35
Changing a WHERE key allocated another executable mapping. Embedding every literal in code made the cache track literal cardinality. Put constants in the invocation frame and key kernels by the actual instructions and column layout. The check reduced 264 RX publications to 8. Preserve rdi across every libm call since later operands may now be frame loads. Test that two invocations sharing a mapping see their own values.

## M37
Formatted numeric outputs and stored integers can differ in representation. Normalize fixture numbers at hundredths, reject excess precision, tag NULL and stored text separately, and compare each row in order. Preserve the original output stream until timing ends.

## M38
Four workers trailed one for indexed C. Dense lookups shortened the 600-operation run to under a millisecond, leaving worker coordination and the dependency chain on its critical path. Report 1/2/4 worker rates separately and focus on eliminating per-statement work in SQL.

## M39a
Point lookups had a hash probe yet cloned column metadata and operator trees. Bind projected offsets anew for each call and cache code by projection width. Keep numeric conversion identical to the previous standalone column kernel, including mixed values and NULL. Check schema changes explicitly.

## M39b
No unversioned ld.lld command was installed. The Clang driver selected the matching LLVMgold plugin automatically. Confirm the final CPU, O3 and instrumentation profile with verbose link output. Do not mix the available LLVM 18 linker with the LLVM 21 tools.

## M39c
A parallel batch starts slower than pre-parsed autocommit on one core. Transaction isolation copies modified tables on first write, and workers still pay per-statement compilation costs. Compare the same atomic mode at each worker count. Report preparation and execution independently.

## M39d
Extracting the projection binder changed the expression parameter from a slice to a borrowed vector. Rust rejected direct slice pattern matching with E0529. Use as_slice before checking the aggregate shape. The full debug suite passed after that change.

## M39e
ORDER_LINE was slow despite a small number of statements. First write cloned all rows to retain an unnecessary worker snapshot. Preserve only displaced rows and initial lengths under exclusive access. Test row addresses as well as values. Undo replacements in reverse order before truncating appends because a later update may have touched an inserted row.

## M40a
Copying a live HA directory can mix generations when the writer recycles slots. Use the publication lock and existing validated refresh before releasing the lock. Republish the resulting state into two fresh replicas. A no-replace rename closes the race between preflight and installation.

## M39f
Throughput measured after preparation overstated the benefit of the first parallel implementation for a one-off workload. Record per-run preparation plus execution and then take the median. Interleave old and new executables against the same immutable input when unrelated host load changes.

## M40b
Per-statement client calls would make each write a separate durable commit. A sized batch can be processed in one transaction. Bound both the payload size and statement count because even short inputs allocate full AST records. Verify every reply before a kill and the entire table contents after restarting.

## M39g
A fast hash probe can still return the entire table. Stock quantity counts repeatedly evaluated two comparisons through the scalar ABI for each of 1,000 candidates. Reuse the validated equality group and compare a dense projection in generated SSE2 code. Distinguish the individual operation timing from overall parallel throughput because a different worker can dominate the batch.

## M39h
Ordered requests bypassed the resident loop and repeatedly bound a full operator pipeline. Column slots and sort keys can be bound at the same time. Keep NULL placement and tie order in a single comparator. Preserve the previous stable sort for mixed values because pairwise numeric and textual coercion can disagree across three values.

## M40c
Limiting each batch to 64 lanes left the aggregate session and worker thread count unbounded. Reserve session slots before spawning, and additional threads before parsing. The first lane always runs on the caller. Kernel I/O timeouts on Linux surfaced as WouldBlock (errno 11) during the stalled-client test. Release the slot before EOF and discard open transaction state on that exit. The first build also showed the validator had parent-only visibility. Expose that one check within the crate so admission and the batch API enforce the same bounds.

## M39i
The numeric cache avoided executable publication on a hit but still emitted bytes, serialized a key and lowered a typed program for every expression. Reuse both ABIs after table binding, with per-site inputs and an exact structure key. Do not use just column count or operation names. The second seeded warehouse had one more successful order lookup. Keep the original 4,851-statement invariant for its default seed and account for the 100 optional OrderStatus reads in independent traces.

## M39j
The lexer converted bad integer and floating values to zero and tested only for a decimal point to classify numeric tokens. A valid exponent was sent to the integer parser. Byte-by-byte casts damaged multibyte strings. Parse directly from validated UTF-8 slices, preserve PL/SQL ranges and reject invalid tokens before passing SQL to the parser. Bounds reflect the current i64 and finite f64 engine types. Existing incorrectly stored data requires independent review.

## M39k
Whole-process system-call totals combined allocator arena growth, JIT publication, thread setup and fixture work. Bracket each phase, separate writable and executable mprotect, and run allocation counters separately from clocks. strace stack addresses were ELF file offsets. Resolve them with the text segment virtual-address delta or addr2line reports unrelated functions. A separate fixed-address allocator probe matched every request and byte.

## M39l
A one-column numeric reply allocated a vector and two strings per row,
plus growth for precision formatting. Write through fmt::Write directly
and reserve one bounded estimate. Numeric equality alone would lose the
sign of negative zero. Test exact float bit round trips and compare to
the unoptimized standard formatter around the integer precision boundary.

## M39m
An unchanged numeric key triggered one complete duplicate scan per changed
row. Bind the key sets once. A current index with exactly as many numeric
buckets as rows proves uniqueness only for an unassigned column. A missing
row, NULL, mixed value, rounded collision or old version must not supply
that proof. Use raw files to compare CLI responses across restarts because
shell command substitution removes trailing newlines.

## M39n
Status and DATE expressions became typed constants after parsing, so the
numeric-only binder discarded every matching template. The ordered NULL
filter also captured literals in fresh native closures. Use typed inputs
and private filter arguments, with full arity and column slots in the
code key. The compiler emits one procedure per shape per table and the
lookup maps are discarded before execution. The live worker trace can
arrive in either order. Compare diagnostics as a set and SQL in input
order. An initial probe exposed a separate nonprojected ordering gap, I11.

M40e. One large batch concealed the cost of individual commits. Original
driver byte ranges restored transaction boundaries without splitting SQL
on delimiters. A private NewOrder trace isolated 14 blocking fsync calls.
More clients raised conflict rates and tail latency without increasing
throughput. Preserve ordering and crash safety when optimizing publication.

M39p. Starting the clock after Batch::prepare was insufficient. An insert
could still enter general SQL dispatch, and the first read of a new width
could publish code. Observe preparation coverage plus executable page
transitions during execution. A clean trace alone can miss a generic
site if setup already populated the native cache. Reject incomplete
plans even in a warm process. C originally timed only between barriers.
Keep that interval as loop_ns and compare launch through join separately.

M39q. An immutable row slice from the index prevented UPDATE from
borrowing the full store at publication. The iterator destructor could
still access the index. The compiler diagnosed E0499 and E0502. Give
validation only the database it reads and confine the position iterator
and generated frame to staging. Return owned changes from that scope.
Do not extend the lifetime with raw pointers. A key proof can populate
or evict a cache entry, so borrow the final slice after proof construction.

M39s. A top-one reply still allocated two buffers per matching text row.
The native scan cloned every selected value before the final ordering
step. Sorting source positions permits projection after FETCH. Keeping
one shared conversion for comparing and writing a slot prevents an
integer or boolean sort key from differing from its projected value.
Measure execution and response construction together on both small and
large results. The allocation probe excludes parsing and compilation.

M40f. A four-table NewOrder blocked on ten consecutive file syncs before
the directory and manifest barriers. Staging the writes and then syncing
serially barely changed elapsed time. Overlapping up to ten syncs shortened
the wait on this device. Keep directory and manifest barriers ordered.
Descriptor limits can prevent staging ten files. Close a synchronized
partial group before retrying an exhausted open. Injecting thread creation
failures verified the caller can finish all syncs serially. A sync error
itself must always propagate.

M39t. An update to one number replaced the row vector and all unrelated
strings. The callback cloned the row before validation and inserted it
into a new hash map even when no key comparisons remained. The generated
loop now stages individual assignments in a reusable vector for that case.
A malformed short row exposed a bounds panic after a prior swap during
development. Check target slots before staging, reserve undo space before
publication and replay whole rows and cells in reverse chronological order.
The staging callback only needs independent frame lifetimes. The compiler
rejects borrowing it through the more restrictive constructor impl.

M40g. A client saw EOF on COMMIT both before and after the manifest
changed. A failed rename kept the old state. After successful rename a
root directory sync failure stopped the writer with the new state already
visible. Inspect the recovered business keys before retrying. An injected
syscall number alone is weak evidence because helper calls are counted
per thread. Check the syscall and actual target in the trace as well.

M39u. Fresh point lookups allocated a position vector for each distinct
ID, even if every row could be found by subtracting the first ID. Actual
keys in other tables repeat in compact ranges. Check the complete
version before using offsets, cap the range by the input length and keep
the original hash path for other numeric domains. Stable reverse scatter
after prefix sums preserves input order without a vector per key. Growing
a compact group on every insert would require repeated array rebuilds.
Switch to appendable hash buckets on the first such insertion.

### M40h — Reporting an unexpected recovered generation

The wrong-generation control stopped on the intended boot, but the
last 35 serial lines only showed a panic. The shell is PID 1, so exiting
on assertion failure triggered a guest kernel panic. Report the expected
and actual generations, emit GUEST_FAILURE and hold init for bounded
host cleanup. A second race allowed grep to run before the child opened
the serial log. Create each log in the parent before background launch.

### M39v — Weak index tokens moved exclusively held tables

Execution profiling attributed a 184-byte allocation to each update.
The local Arc::make_mut implementation moves even a uniquely owned table
when a Weak exists. A temporary weak version alone triggered this on
unindexed writes. Release only the local matching tokens before mutation
and restore the surviving proofs afterward. Check the address after
each operation. In the failing test the allocator reused the original
address after the second move, hiding both moves in a final-only check.
DDL reports the table name and stored integer values retain their variant
even when direct SELECT projects them as decimal text.

### M39w — Short count replies grew on every write

The old one-worker trace recorded 4,600 allocation and growth requests
for 2,300 write replies. Rust's local format implementation estimates no
initial capacity when a placeholder leads a short template. A new batch
with 1,024 mixed replies reallocated 1,038 times. Reuse mutation::Kind
for singular strings and reserve the decimal width and plural suffix for
other counts. Keep the full owned SQL response in the timed section.

### M40d1 — Check outgoing size before acknowledging a write

A small request could produce a large reply. The previous service emitted
a 65-byte result with a proposed 64-byte limit, including after INSERT
RETURNING. Rejecting only at the socket would leave a published write
behind an error. Enforce the rule before Session::complete retains or
publishes a transaction. For batches reserve separators first, then charge
each successful statement once across all lanes. Test the separator alone
crossing the limit and verify the recovered generation. UTF-8 limits count
bytes. Row formatting must check an individual text field before copying.

### M39x — Empty budgets and unlimited results

The same two-row result made 16 visits to the byte accounting writer in
each unlimited SELECT path. The safety check for HA had become part of
every formatting fragment in the embedded API. Select the concrete
writer before rendering, then reuse the same formatting logic. Test a
zero-byte allowance separately from an absent allowance and count bytes
through the exact end of a multibyte result.

### M39y — Pending orders and preparation

A district equality still tested every order for pending status.
Statement traces showed most of the latency was outside the index build.
Checking the numeric order of the borrowed group allows a native exit
after the first match while keeping stable ties. A proof from a prior
statement would be unsafe after an out-of-order update or append.

A negative literal in the test INSERT made strict preparation return
ORA-02070 before execution. The parser stores a unary expression and
the insert binder accepts only literal nodes. The live control and
regression use priorities 1 and 0, which preserve both inversions.
I13 tracks support for signed SQL constants separately.

### M39z — Stack formatting for integers

Removing the byte check alone left the cost of constructing generic
formatting arguments for every whole number. A counting writer observed
218 such calls across the signed-boundary fixture and header controls.
Convert digits through the local itoa buffer and append the exact fixed
suffix for round-tripping whole floats. Keep the original f64 checks
for negative zero and the precision limit. The short-lived stack slice
must be consumed before another conversion reuses the buffer.

The numeric RETURNING recovery check initially expected generation 2.
The initial empty database is already generation 1. Check initial STATUS
before counting DDL and DML commits. The rejected reply must leave the
preceding generation unchanged after a cold restart.

### M39aa — Coordinate bounds and paired profiling

A repeated primary value sent all districts to the predicate. Dense
pairs allow a single offset and preserve duplicate order. Check each
coordinate before flattening. A primary key one past the upper endpoint
could otherwise address the next district. Use widened subtraction and
checked multiplication for a rectangle spanning the full i32 domain.
Keep single-key proofs independent, even if every pair is unique.

One initial cold-build trace took over 600 µs. The same binary ran near
400 µs when the host load changed. Alternate both diagnostic binaries
on a fixed CPU and separate the first build from subsequent calls.
The predicate savings are substantial. The first build remains costly.

### M39ab — Signed literals and precision

Strict executable preparation rejected even -2 while ordinary inserts
succeeded. The sign made the value a unary expression. Folding only an
immediate signed number at the VALUES item boundary retains precedence
and lets the native insert binder reuse the literal path. Checking the
live CLI alone missed a different problem. It showed the same rounded
large number on both builds. Check raw stored integers and zero sign
bits separately from rendered results. I14 tracks projection loss.

The syscall report recorded signed reply probes but its publication
assertion only covered the warehouse execution phase. An injected
publish=1 in a copied 1,024-statement report passed. The assertion now
checks prepared_replies too. Keep setup markers outside that interval.

### M39ab1 — Rounded ties

The same two integers matched one equality and an UPDATE changed both
rows. Projection also rounded i64::MAX up to 2^63. A lossy hash bucket
is valid only when the residual check is exact. Both the numeric residual
and output used that same lossy conversion. Keep wide integers in typed
native code and separate wide and narrow parameterized programs.
Recheck mathematical ties in i128. Disable a packed or ordering shortcut
for ambiguous domains and retain the complete native scan.

A second test then exposed debug overflow in typed arithmetic that had
previously been hidden by floating conversion. Check both endpoints
when changing admission to a native path. Widen before arithmetic and
use the existing SUM conversion to store an exact i64 when possible.
The same logic covers ABS and integer negation. A zero divisor remains
NULL in SQL. MIN modulo -1 is well-defined even though its quotient
does not fit in i64.

## M39ab2a — Borrowing output across a transaction

A closure that captured a mutable pool could not return the SQL slices.
Rust inferred a reborrow scoped to one FnMut invocation. An explicit
argument carries the caller's lifetime through completion while the
transaction remains local. Pass output storage separately from tables
and the plan so it can survive publication and socket writes.

Two pool tests initially failed at strict binding with ORA-02070.
The direct projection pattern requires WHERE. Keep unfiltered queries
in the general API comparison and use a matching predicate to exercise
the fully prepared projection. Check which path ran before interpreting
allocation results.

A fixed allocation-count ceiling alone accepted an altered warm sample
that requested a full payload. Growing one large buffer can copy the
entire output while adding very few calls. Compare warm requested bytes
against a separately metered owned copy of exactly the same replies.
Track that sum separately from live memory and linker-visible copies.

## M39ab4a — A repeated pointer can be a new allocation

The old fragmented input reader passed a test comparing addresses across
two callbacks. The allocator reused the address after freeing the first
String. Assert that the caller's live scratch still owns that pointer
and has enough capacity between invocations. Both old-reader negative
controls then failed. The complete-frame test compares addresses while
both borrows remain live.

## M39ab2b.1 — A count before the first projected row

The unordered path needed a second pass because the row count precedes
column names. A 128-hit test captured a vector of 128 positions. The
current candidate set bounds the final count. Reserve only its possible
extra digits, then right-align the real count on completion. Exclude
unused digits from the visible reply and account for any added digits
before publication. A single-reply boundary test is necessary because
the shared batch counter alone can reject excess bytes and conceal a
mistake in the field writer.

The first fused site still entered a callback after the last hit. The
counter measured 65 invocations for 64 candidates and disassembly showed
an indirect iterator call. A concrete exact-size cursor exposes both the
original count and remaining positions. Close the result at the final
candidate, including a rejected last row. Use the candidate count as
the provisional prefix so a complete scan needs no rewrite or padding.

Clearing one bitmap word was much cheaper than resetting 64 references.
Updating that word for every dense cell cost more than the saved writes.
Visiting only set bits helped sparse rows on both CPUs. Time reset,
population and consumption together before picking a representation.

A producer with a writable mapping received EBUSY when sealing against
all writes. Unmapping it first worked for immutable replies but repeated
file creation and mapping cost more than the stream. Future-write seals
let an established producer keep writing, and the receiver saw those
writes before notification. Publish only session-authorized results and
require completion before slot reuse. Check seals before trusting size.

A rollback assertion after a stalled ACK failed with EPIPE. strace
showed two recvfrom calls timing out together, one on the session
waiting for ACK and one on the idle observer. Use a new observer for
the post-timeout count. Do not weaken admission timeouts for a test.

The warm mapping was faster in a direct process probe but slower for
CLI output to a pipe. Traces showed the ordinary Rust io::copy path
already splices socket data to a pipe, while a shared mapping requires
write and ACK. Regular files used many reads and writes on the ordinary
path and benefited from the mapping. Keep negotiation opt-in and test
the actual destination. Never substitute a null sink for a consumer.

The warehouse check read sSeoul as the ninth field because awk splits
spaces within street addresses by default. Cents are the final field.
Use that field for the initial and final row and sum bounded payment
amounts independently from the request records.

A short pause before sched_yield reduced the median observed yields
only from 276 to 269.5 versus the subtotal-only build and lost all four
four-worker throughput comparisons. Keep the simpler wait. Separately
verify the count of locks and complete results. A syscall count by
itself is not a throughput result.

A cached equality probe still created a temporary reference-counted
version token and swept unrelated entries. A source counter showed
5,451 creations for eight successful builds on trace A. Compare against
the live Arc address while each retained Weak reserves its allocation.
Release the completed worker group before switching tables. Count the
refresh tokens separately from hits. An eight-build workload still
requires 1,600 refreshes after mutations with this design.

Rotating four engines and reversing every second trial changes which
one runs first overall but can still bias the relative order of one
pair. Inspect the sequence of the exact pair under review. Use equal
numbers of old-first and new-first runs for the SQL-only repeat.

The cold grid probe failed with E0133 despite SSE being an x86-64
baseline feature. Rust's target_feature call rules require a compatible
caller or an explicit safety argument. Restrict the hint to x86-64 and
use a checked reference to the actual future cell. Never use the hint
as evidence that a row exists or that its key can be indexed.

The STOCK worker spent more diagnostic time dropping the predicates
and assignments of 1,000 updates than executing the native mutation
loop. The earlier allocation guard counted only new requests during
execution, missing frees of vectors allocated during preparation. Track
both. Share schema-bound kernels, keep mutable argument frames local
and move typed literals out of binder scratch. The initial array syntax
required Copy, which a SQL Value owning a String cannot implement.
Use an inline const to construct each empty slot independently.

Full scans became slower even though they freed fewer vectors. In the
two-column projection, sixteen statements invoke the numeric predicate
16,384 times at size 1,024. The new shared frame uses extra argument
checks and the numeric helper spills two arguments onto the stack.
Keep the full-scan control separate from the statement-heavy workload
and measure each candidate before attributing the slowdown. See I16.

Passing two slices and the result type to a separate helper introduced
stack arguments on x86-64. Combining metadata into a single object
removed those arguments but did not consistently improve the trial.
The same source built in a diagnostic crate also timed differently from
the actual release. Validate any inlining decision in the shipping
build and keep the typed and numeric exits intact.

The historical owned update lost all pairs against 728d127 while the
borrowed update beat the recent releases. The older runner calls execute
and the newer runner calls execute_into. Compare like ownership first.
Use both entry points within one executable to isolate the remaining gap.

### M40i — Autocommit write contention

The durable benchmark repeated hundreds of successful SQL executions
because another writer had advanced CURRENT by commit time. In a blocked
publication probe only 18 of 60 writes committed without resubmission.
Queue complete standalone DML and writing batches before taking the
snapshot. Keep the original stale-generation check for explicit
transactions and request paths whose writes are only known afterward.

The first queue implementation passed the contention test but a
two-worker read still received ORA-00020 with one extra worker allowed.
The blocked batch kept the parser's reservation even after all its
workers had exited. Confirmed the two waits with Linux wchan and
reproduced the reservation leak in a unit test. Release that capacity
before waiting, then reserve it again before execution. Do not hold
the queue state mutex while waiting, computing, syncing or waking a peer.

### M40j — Appending to a durable table

A five-row append wrote two 563,386-byte ORDER_LINE files. The
publisher only distinguished an unchanged Arc from a new table.
Check for an exact prefix before selecting a cumulative suffix. Use
bitwise float comparison because a SQL match can hide a storage change.
Cap the encoded size before allocating and switch to the inactive full
slot if the suffix gets too large. Never recycle the live suffix, even
when several intervening commits touched only other tables.

The mixed-damage recovery probe returned ORA-00904 after recovering
all four rows. The same query failed on 2198133 without damage.
resolve_order uses projected names only. Include ID in the fixture and
assert the complete ID and text pairs. Track hidden order keys in I18.

A standalone encoding probe could not import the private Sequences
alias. Included that exact declaration from sql/mod.rs in the scratch
crate without changing product visibility. The identical saved input
and output images validated both encoders before timing.

Removing the client copy did not guarantee faster responses. The
1.54 MB client slowdown on CPU 44 reproduced on the previous build.
Repeat with the order reversed and compare the same response sizes
before attributing a transport timing change to storage. See I19.

### M40k — Replica directory synchronization

The two directory calls overlapped by nearly 6 ms but together still
occupied about 12 ms on the host device. The second call itself took
nearly 12 ms. The overlap-only release also lost six of eight pairs on
the repeated NewOrder control. Count the calls in the full workload.
Use a prior successful directory barrier for existing names, keep
every file sync and force both directory barriers on first publication
after election and on any missing name. Never infer durable creation
from existence after a previous process died.

The rename fault returned a successful commit when filtered on CURRENT.
A minimal strace probe showed that the source path controls filtering.
Use CURRENT.next and verify both arguments. A merged trace puts the
closing parenthesis of an interrupted call on its resumed line.
Check descriptor paths through the closing angle bracket and require
both completions before staging the manifest.

A trial boot loop reached all four original marks but bash failed at
its final echo. The on-disk test script had been expanded while the
earlier process still had it open. Its saved offset pointed into a
quoted string. Freeze live scripts until their readers exit and run
the new suite from its beginning. A script syntax check alone cannot
verify what a process that is already running will read.

The traced directory calls looked much more expensive than the gain
in the untraced workload. Independent sampling showed relatively few
old directory waits and many waits on changed data, the manifest and
the root. Keep syscall ordering evidence separate from latency tests.
The nominal SQL releases also showed different timings despite being
identical files. Check the executable before diagnosing code generation.

### M39ac2c. Separate tables before attributing a worker delay

The worker containing ORDER_LINE remained slow after numeric inlining.
Its timing combined three tables. Per-table probes exposed 3,000
DISTRICT update predicate calls for 300 matched rows. A uniform floor
blocked the existing paired-key lookup. Timing identical precompiled
batches over 2–64 rows showed when the extra index work paid off.
Use the lower floor only for paired predicates and retain residual
tests. One-off statements can still be slower on small tables.

Running the same rollback fixture in the standalone SQL shell and the
HA socket gave different answers. The shell parsed a bare BEGIN as
an empty anonymous block. Check transaction entry explicitly in each
frontend. Tracked separately as I20.

### I20. A transaction start can look like an empty anonymous block

A standalone BEGIN reported successful PL/SQL execution. ROLLBACK
left the updated row visible and a killed -d process reopened with
an uncommitted insert. HA recognized plain BEGIN using the original
line, but a trailing SQL comment bypassed that test. The block parser
accepted an empty body without END. Match complete start commands on
the already lexed keywords before dispatch and open a real snapshot.
A second start must preserve the first transaction. Check old savepoints,
real PL/SQL, EOF and SIGKILL in addition to looking at the first reply.
The legacy JSON writer still has no power-loss protection.

### M39ac2d. A first-match optimization can still reread the entire group

ORDER BY with FETCH FIRST evaluated only 2,920 or 3,029 order
candidates in the two traces. It still submitted more than 22,000
positions for monotonicity checks. The proof was local to one
statement. Keep only successful proofs on the existing versioned
index, identified by a group's first position, physical column and
direction. Discard proofs when keys, order values, membership or the
table version change. An update to another column can change which
row passes WHERE. Always run the native predicate, even with a valid
order proof. Count the two types of visits independently.

An apparent 11–13% full-scan loss compared two releases across an
intervening transaction fix. Rebuilding the immediate predecessor
and rotating all three showed the drop already present there. Match
the saved binaries and include intermediate releases before assigning
a cause. Identical instruction counts alone cannot explain the timing.

### M39ab5c. Separate typed row ownership from the final text path

The shared client already avoided a private payload buffer, yet single
SELECTs cloned all projected text before formatting it. The old text
probe measured only typed rows, which callers can retain. Added a
separate single_text sample and traced the first rejected row. Reuse
the prepared projection writer for standalone text, keep typed rows
available and strip only spare leading count digits in an owned result.
Time the entire client path too. Avoiding owned cells does not remove
the final publication copy or guarantee a faster transport on every CPU.

At 1.54 MB the older binary alternated between fast and slow delivery.
Reversing the order of connection setup moved 630–715 process minor
faults per response to the other transport. Both new sessions had a
median of zero. Check setup order as well as sample order, and report
the previously fault-free comparison separately.

### M39ac2e. Separate fixed constraint locations from live proofs

STOCK had no declared constraints, yet 1,000 updates visited 51,000
schema slots. The mutation frame rebuilt key descriptions, checked
columns for CHECK expressions and examined each required flag. Bind
slots once in the worker's table order and advance them at the existing
group boundary. Include a read-only group between writes in the test.
A key assigned by the current statement or invalidated by an earlier
write must still be checked on the current version. Continue to
validate earlier staged rows and the final assignment to each slot.

Extending the timing probe initially failed at index 55 of 48.
Each timing slot has a second counter 24 places higher. Expanded
the scratch layout and separated the new visit counts at 56–61.
The numbers from the failed run were discarded.

The set-oriented validator first rebound once per candidate. Six
bindings for three source rows and two INSERT ALL destinations exposed
this. Store metadata beside each destination's pending rows. The
same workload now binds twice and a late error discards both sets.

Counting STOCK binds over the whole replay produced two events. The
first came from the fixture load. Recording prepare and execute markers
showed exactly one bind before each marker and none after execute.
Scope the counter to the operation being tested.

### I22 — MERGE destinations and HA errors

An aliased target left a dot at the expression parser. A missing
unqualified column instead reported success, even on empty input.
Read destination tokens separately, validate ownership, and resolve
both lists against the destination schema before visiting the source.
A bad target must reach embedded blocks through parse_stmt as well.

An HA probe initially expected a second independent identifier error in
an already failed transaction. Session::execute rejects further work with
ORA-02091. Exercise each error after a fresh BEGIN, verify that COMMIT
fails and ROLLBACK restores the original generation and rows.

A direct check of a quoted write showed NULL on display even after a
plain INSERT. Adding a sibling V revealed the actual collision. The
wildcard read returned V twice. Inspect both stored values and SQL
output, and use distinct values in columns sharing a suffix.

### I23 — Dots inside quoted column names

The wildcard path produced two copies of the last field, while
explicit SELECT returned NULL and strict preparation failed with
ORA-02070. A literal dot inside a name and a qualifier separator had
the same representation. Retain the quoted SQL spelling on the final
component and decode it when binding a slot. Reuse the same rules for
column labels, required join columns and partial predicates. Preserve
the distinction between a literal star and a wildcard in the query.

A second aliased column still projected the first column after this
fix. The SELECT list is parsed before the FROM aliases are available.
Bind its owners once after FROM, including expressions and qualified
stars. Isolate inner and compound SELECT scopes. Verify the result
with different values on both sides of a join.

### M39ac2g — Journal only the completed swaps

Prepared points had constant allocation counts but growing buffer
traffic. The worker staged a new value, swapped it with the old one
and moved the displaced record into a second growing vector. Compare
requested bytes and reallocations as well as allocations. Write into
the journal directly and bound the initial reservation for misses.
A statement may fail after filling some slots. The length of the
journal alone cannot distinguish a pending value from a before-image.
Advance the applied prefix only on a successful swap and undo that
prefix in reverse before discarding appended rows.

The first one-row setup check expected a plural reply. The live
server returns “1 row inserted”. Verify singular controls independently
before attributing a test failure to the allocator.

### I26 — Disposable query names and durable writes

A SELECT under a WITH definition returned the expected 42 yet left
ACCOUNTS missing. A later audit write committed that catalog. Removing
a binding by name destroyed both the temporary and its predecessor.
Build a shallow query snapshot when materialization is needed, resolve
WITH inputs before dependent inline views, replace bindings only there
and let ownership end the scope. Verify the catalog after another
statement commits and the process dies. A read-only autocommit test
alone discarded the damaged session and missed this failure.

### I25 — An ignored destination can publish peer changes

A mixed UPDATE silently changed only the valid column and a named
INSERT wrote NULL instead of reporting the missing destination.
filter_map and conditional per-row lookup both dropped unknown names.
Make destination binding fallible. Validate before entering any
row loop, including empty sources and untaken FIRST branches. Keep
a per-branch column order and share the pending rows by real table,
so a synonym cannot evade uniqueness checks. Compare the generation
and each affected table after killing the server. Matching row counts
alone cannot detect a publication to the wrong destination.

### M39ab5c — Verify the data path as well as the output

Both transports printed identical files even with an undersized slot.
A functional comparison alone missed the socket fallback. Check
descriptor delivery, read-only mmap and total post-handshake socket
bytes. With strace -s 0 the descriptor array was abbreviated and
the first counter mistook the setup byte for payload. Identify the
SCM_RIGHTS exchange and the named mmap separately. Keep trace strings
suppressed and prove rejection with an actual 64 KiB slot.

### M39ac2h — Count both sides of a prepared operation

- Symptom. The single-hit UPDATE fixture reported 12 allocations and
  no buffer growth, yet released 104, 296 and 1,064 allocations at
  increasing sizes.
- Cause. The binder allocated a separate SET list per statement.
  The native execution frame destroyed it later. Looking only at
  allocations while executing missed every one of those releases.
- Resolution. Store all assignments for a worker in one vector, give
  each UPDATE a checked range and keep worker cleanup in the timing.
  All three sizes now free 41 allocations.
- Lesson. Compare allocation, growth and free counts across phase
  boundaries. Measure full execution separately from instrumented
  table timings when object lifetimes change.

### M39ac2i — Moving destruction earlier

- Symptom. A faster group loop coincided with greater teardown time.
- Cause under test. A consumed prefix could avoid a later cold pass
  but also adds iterator work to every update.
- Resolution. Kept grouped destruction after the early release
  experiment lost at both one and four workers. I28 remains open.
- Lesson. Check the projected gain in the full prepared interval.
  Per-group timing cannot establish a benefit from moving a drop.

### M39ac2j — Check the whole binding layout

- Symptom. Every shared assignment occupied 208 bytes even though
  the typed argument object occupied only 88.
- Cause. A Rust enum must accommodate its largest variant. The local
  binding held source and machine code together throughout execution.
- Resolution. Reuse storage for those phases after verifying the
  emitter takes ownership of its operands. Keep an x86-64 regression
  bound on the full assignment, including the destination column.
- Lesson. Inspect the containing type and requested vector bytes
  before changing the inline literal count or adding an allocation.

### M39ac2j — Complete fixtures and independent probe counters

- The first C replay exited at input.c because the extension-based
  scratch copy omitted requests. Restored the exact file and compared
  both input sets. The discarded partial run contributes no timings.
- The original per-column ORDERS probe shared two slots with the new
  argument and numeric timers. Removed the redundant timer from both
  isolated trees. Require disjoint timer ranges, including each
  timer's event count, before using the diagnostic numbers.

### M39ac2k — Fewer comparisons did not predict release timing

- Symptom. Moving the local-only schema binder inside the match
  improved the isolated build and removed a redundant tag comparison.
  The release build lost on both mixed-workload comparisons.
- Cause. Scratch and production builds use different compilation and
  link settings. The tag count alone does not account for all of the
  generated code. The precise timing cause is still unproven.
- Resolution. Rejected the experiment. Use both binary orders and
  keep the same release build and execution boundary for decisions.

### M39ac2l — A consecutive group can start away from zero

- A projected run beginning at row three contains four rows, although
  its exclusive table end is seven. Native streaming uses the original
  count to size the header and finish it after the last row.
- Keep the count relative to the run, and verify total and remaining
  separately after consuming the first candidate. Preserve a distinct
  empty hit for a proven miss. Passing no index would scan the table.
- The live rollback case initially kept its updates. Standalone writes
  auto-commit in this mode. Issue BEGIN before staging both changes and
  verify the actual values after rollback.

### M39ac2m — Keep the type of a numeric input when binding

- Symptom. Prepared warehouse execution checked 13,360 or 13,372
  column names even though every visit already had a bound entry.
- Cause. An absent column and the row-number pseudocolumn both
  produced None. The native frame loader had to classify each name
  before deciding how to obtain its value.
- Resolution. Store the input kind with the schema binding. Read
  the row number from the current row, never from the bind-time
  schema. Keep unbound scalar evaluation allocation-free for slots.
- Lesson. Check variable classification inside the timed phase
  separately from binding and verify that the same executable can
  serve multiple bindings without leaking column positions.

### M40n, 2026-12-28

- Slow four-client samples were absent from the earlier syscall trace.
  Timing writer stages inside a disposable build found that the three
  sync phases explained the additional wall time. The reverse run also
  slowed on A. Avoid summing queue waits with the active writer.
- A ten-file group was flushed before staging the marker. Delaying
  the flush until the next data open lets four changed tables and the
  catalog use the same final sync round as a new marker. The marker
  may survive an error. Require promotion and cold recovery to ignore it.

### M39ab5e, 2026-12-28

- A Rust consumer needs an actual reference to the mapped bytes.
  The existing CLI passes a raw pointer to write(2). The seals cannot
  prevent the original writer from modifying the mapping. Require an
  explicit trusted-publisher contract and constrain the borrow to a
  callback. The pointer check, panic and server death cases verify the
  lease. The compiler rejects returning the slice.
- A previously used milestone name reused an ignored scratch directory
  and overwrote temporary helpers and some raw logs. The earlier recorded
  measurements, source, trace inputs and executable remain available.
  Allocate a new scratch directory with an exclusive mkdir before
  writing any scripts. Keep M39ab5e separate from the old M39ab5c.

### M39ac2o, 2026-12-28

- A native loop still made 11,500 Rust calls for 3,500 write candidates.
  Separate fetch, predicate and action entries plus one final fetch per
  statement accounted for the difference. Use the existing exact-size
  cursor to stop at the last input. Test rejected rows as well as hits.
- Moving stage methods under the constructor implementation required
  the second lifetime to outlive the first through a mutable reference.
  Operation closures accept independent frame lifetimes. Keep the bound
  only on construction and execution. Return a row borrowed from the
  original table, independently of the mutable predicate borrow.

### M39ac2p, 2026-12-28

- The worker used a weak version token despite owning every mutation
  of its current table. The shared lookup directory assumed it could
  be called across arbitrary versions. Use the strict binder and
  existing rule queue to bound the tokenless lifetime, keep copy-on-write
  for outside observers and separately count builds and token creation.
  Test real indexed data. The repeated point fixture has only one row.
- The first live run in new scratch could not import transfer. The
  fixture scripts call a sibling framing helper. Copy that dependency
  too and resume at the interrupted live check.

### M39ac2q, 2026-12-28

- A constant warehouse coordinate caused Grid::build to discard two
  checked integer columns. The fallback reread each row to produce a
  primary index. Reuse the primary values with their signed origin
  and one-slot-per-row limit. Distinguish a completed primary index
  from a rejected gather. Keep the live secondary predicate.
- A CLI rollback initially left 11 of 12 hits. Each write was
  autocommitted after the preceding COMMIT. Opening a transaction with
  BEGIN before both edits restored all 12 hits on ROLLBACK. Include the
  transaction boundary explicitly when testing snapshot restoration.

### M39ac2r, 2026-12-28

- A direct six-row build entered the external coordinate validator
  six times. Both scatter passes also repeated its lower and upper
  checks. The gather had already established the complete rectangle.
  Reuse that proof only for values from the same gather. A flat slot
  bound alone is insufficient on probes because one out-of-range
  axis can still name a slot inside the rectangle.
- Repeated ORDER_LINE builds sped up in two link orders, while initial
  construction was even across 96 pairs. Repeated construction on the
  same allocations excludes much of the first visit to the rows.
  Report both measurements separately from end-to-end throughput.

### M39ac2s, 2026-12-28

- A legal input sort key failed with ORA-00904, while an invalid
  qualifier could bind to a same-named output alias. The parser
  reduced identifiers to display names too early. Preserve their
  SQL spelling and resolve the visible and source namespaces before
  choosing physical positions. A quoted numeric name is not an ordinal.
- A trailing compound order affected only the last input because its
  parser consumed the outer clause. Stop at the set boundary unless the
  operand has its own parentheses. Resolve set keys on the left labels.
- A string constant named after a column caused a sort by that column.
  Elide literal keys, retaining the presence of ORDER BY for WITH TIES.
  An empty key list after constant elimination makes every key equal.
- A SQL NULL tied with literal text 'NULL' during FETCH. The sort applied
  explicit NULL ordering but the cutoff used a text fallback. Use the
  same comparison for both, including all remaining keys after two NULLs.
- A scratch driver named random.py shadowed the standard random module.
  Renaming the probe before running the independent model restored its
  deterministic seed. Keep driver names separate from their imports.

### M39ac2s1, 2026-12-28

- An old primary's catalog failed after adding offset and tie options
  to Compound. Bincode encodes fields and enum tags positionally,
  including SQL embedded in durable views and routines. Restoring the
  original fields and appending QueryTail preserved the old bytes.
  Check an actual prior catalog as well as a current round trip.
- An outer ORDER BY replaced the inner FETCH in a parenthesized
  compound. Generate a separate result stage when the child already
  has a sort or limit. Assert which row survives both stages.
- The native dispatch macro expands each pattern in a let statement.
  A bare alternation failed to compile. Separate entries reuse the
  same execute_select function and keep the existing macro unchanged.

### M39ac2t, 2026-12-28

- Standard CURSOR q IS failed on OPEN while q CURSOR IS succeeded.
  The declaration loop consumed the keyword as a name. Recognize the
  leading form only when IS follows the name. Reuse the existing
  native cursor declaration before TYPE filtering. This preserves a
  variable named cursor and a quoted cursor named "TYPE".
- A procedure call written without parentheses failed before entering
  the procedure, obscuring the declaration test. Use pc() to isolate
  OPEN. Track the bare call and quoted scalar behavior separately.

### M39ac2u, 2026-12-28

- A prepared read copied a 408-byte payload at every SELECT, followed
  by two 160-byte moves outside packed counts. Moving the queue entry
  and the frame's predicate hid this cost from allocation counters.
  Borrow the front entry and the offset array during the synchronous
  JIT call. Drop the completed prefix in place. Verify identity in a
  native test and count linker-visible copies separately from timing.
- Check the pinned deque source before selecting a removal method.
  truncate_front was unstable in this toolchain. Dropping drain(..1)
  on a nonempty queue runs the entry destructor and advances the head
  without copying the suffix. Retaining every predicate until worker
  exit would extend scratch lifetimes.

### M39ac2v — Indexing point lookups left a full stock scan

- Each indexed C run still touched 100,000 quantity cells after
  New Order. The point index answered district reads only. Use
  the last stock write barrier to build a cumulative count without
  an additional synchronization point. Test strict comparisons
  with fractional quantities before adopting the technique.
- A phase timer alone omits the work moved into Payment. Check the
  full launch-to-join interval against the old executable. SQL can
  write a quantity between arbitrary counts, so the fixture's fixed
  phase boundary cannot serve as a database invalidation rule.

### M39ac2w — Count-only work reached the general SELECT frame

The first prefix implementation improved the 100-count probe but
slowed one count and the complete fixture. Inspecting the linked
Plan::run showed the stack frame had grown from 424 to 1,272 bytes.
The optimizer had inlined the histogram builder and copied the
finished array from the stack to the heap. Keep the packed path out
of line, increment the final allocation directly and use the exact
integer cell without floating conversion. Recheck every comparison
at both numeric extremes. The 100-count time saving grew to 31.27%,
and the one-count slowdown disappeared. Check each query group and
the entire mixed workload before claiming an engine speedup.

### M39ac2x — Pending rows and the cost of predicate order

The C worker consumes a pending-order queue. Ordered SQL already
stops on the first pending row, yet its emitted filter still tested
both keys for each completed order. In a diagnostic reorder of the
same query, the filter rejected completed rows with one NULL test
instead of three calls. Move positive NULL guards first during
emission of pure AND terms. Preserve all bound slots, keep the
remaining conditions in order and evaluate the current row on every
lookup. A cached winner would be unsafe when an earlier order
becomes pending again. Separate table timings and whole-workload
timings can diverge. Diagnose both before attributing a change to
a particular instruction.

### M39ac2y — Moves hidden by the prepared execution API

An owned UPDATE moved from a queue to the callback and its predicate
moved twice more. Allocation measurements missed all three copies.
Compare optimized disassembly with separate link-time copy counters.
Borrow the queued value, run the generated loop and dispose of the
finished binding in place. Preserve the worker's staged writes.
The 84% decline in measured memcpy bytes translated to a small rate
change. A fixed-path repeat with identical controls did not reproduce
the initial large four-worker slowdown. Isolate each table as well.
A separate one-row key proof gap was visible only after counting
the tiny WAREHOUSE group's allocations and varying its text fields.

### M39ac2z — Check for a competing row before copying values

A single WAREHOUSE row took the most allocations of all eight
groups. A small table cannot supply the numeric index normally used
to prove a key distinct. This led to copying the complete row and
six untouched fields for every payment. Use current cardinality
before collecting conflicting keys and let the existing cell path
check required values. All fourteen text and key variants now need
12 allocations per group. Counting at preparation would allow
duplicates after an earlier insert, so test that transition inside
one native batch. A different check protects parent changes at HA
commit. Standalone publication is missing that check (I41).

### M39ac3a — Parent changes at publication

Checking a new child row on write missed a later removal of the
parent. The local shell even persisted this state on COMMIT. Trace
the statement and publication calls independently. Reuse the HA
database check at explicit local commit. Keep an autocommit
candidate detached from the local file until validated, including
for joined writes and MERGE. A failed standalone COMMIT leaves the
transaction open for a repair or rollback. A raw byte comparison
on the active file distinguishes rejection before saving from an
error returned after an invalid write. Reopening metadata is a
separate test and still fails for legacy JSON (I42).

### M39ac3b · standalone schema loss and unbound keys

- Symptom. A fresh process accepted an orphan, deleted its parent and
  accepted duplicate keys and a negative CHECK value. A quoted comma and
  bracket split a single UTF-8 row into two.
- Cause. The encoder wrote column flags only. The scanner counted
  delimiters inside text, silently defaulted constraints and ignored
  parse failures. A missing local column also skipped row validation.
- Resolution. Use typed versioned schema metadata and an ordered map
  visitor. Stage both inputs. Resolve key columns before traversing child
  rows. Reject broken declarations at publication even for empty children.
- Lesson. Check two independent processes, file bytes on rejection, old
  files and damaged metadata. A nullable value and an unresolved column
  require different treatment. Preserve original schema sources because
  earlier files cannot supply lost declarations.

### Standalone publication failure on ENOSPC

- Symptom. Injecting a disk-full error left a zero-byte db.json.
- Cause. Opening the committed file with O_TRUNC preceded its write.
- Resolution. Use an exclusive directory lock and publish a synced staged
  snapshot through rename followed by directory sync. Stop SQL after an
  I/O error and reopen to resolve the outcome.
- Lesson. Test the filesystem boundary, including rename and subsequent
  directory sync. Success in one syscall can precede an uncertain outcome.

### TPC-H SF1 decimal predicate boundary

- Symptom. Q6 returned 75,207,768.19 after accepting equivalent date syntax.
  The kit answer is 123,141,078.23.
- Cause. The computed floating-point upper bound excludes 0.07 from an
  inclusive discount range. A three-row SQL probe reproduces the omission.
- Resolution. Kept throughput unavailable. Summed the original DBGEN
  rows using integer arithmetic and reproduced both totals by including
  and excluding the 0.07 bucket.
- Lesson. Validate answers before timing. Include both computed decimal
  bounds in regression cases.
