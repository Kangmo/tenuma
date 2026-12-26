# Oracle Database Internals → Rust Clone Design

> Status: RESEARCH + DESIGN ONLY. No source code changed by this document.
> Target: `~/projs/oracle-rust` — from-scratch Rust reimplementation of an
> Oracle Database 23ai-compatible DBMS server, derived from binary RE of the
> reference `oracle` binary and `libclntsh.so.23.1`. SQL surface milestones
> M1–M10 are done; M9 (protocol parity with the real `sqlplus` client) is in
> progress. This document maps Oracle's storage, logging, transaction, and
> tablespace internals to a pragmatic Rust design that is **23ai-compatible
> at the SQL surface**, single-host, no RAC, no ASM (plain files),
> correctness first, performance second.
>
> Conventions: "Oracle" = the reference implementation. "Clone" = this Rust
> project. Every external claim is cited as a Markdown link. Where the
> clone deliberately diverges from Oracle's on-disk format, that is stated
> explicitly — SQL-surface compatibility does **not** require byte-identical
> `.dbf`/redo formats unless a future milestone (media recovery / import of
> real Oracle files) demands it.

## Sources consulted

Primary Oracle documentation (preferred):

- [Logical Storage Structures — Oracle Database Concepts](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/logical-storage-structures.html) — blocks, extents, segments, tablespaces, ASSM/MSSM, locally vs. dictionary-managed.
- [Transactions — Oracle Database Concepts](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/transactions.html) — SCNs, transaction structure, commit/rollback.
- [Data Concurrency and Consistency — Oracle Database Concepts](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/data-concurrency-and-consistency.html) — ITL, read consistency, undo-based reconstruction, `snapshot too old`.
- [Managing the Redo Log — Oracle Database Administrator's Guide](https://docs.oracle.com/en/database/oracle/oracle-database/26/admin/managing-the-redo-log.html) — redo records/change vectors, LGWR, circular log groups, SCN assignment on commit.
- [Managing Tablespaces — Oracle Database Administrator's Guide (23ai)](https://docs.oracle.com/en/database/oracle/oracle-database/23/admin/managing-tablespaces.html) — SYSTEM/SYSAUX/undo tablespaces, restrictions, online/offline/read-only.
- [Managing Undo — Oracle Database Administrator's Guide](https://docs.oracle.com/en/database/oracle/oracle-database/26/admin/managing-undo.html) — undo purposes, retention, failure modes.
- [Managing Database Storage Structures — Oracle Database Administrator's Guide (19c)](https://docs.oracle.com/en/database/oracle/oracle-database/19/admqs/managing-database-storage-structures.html) — file inventory, SYSTEM/SYSAUX/UNDOTBS1/USERS, permanent vs. undo tablespaces.
- [Log Writer Process (LGWR) — Oracle Database Reference / DBIAD](https://docs.oracle.com/en/database/oracle/oracle-database/26/dbiad/db_LGWR.html)
- [Database Writer Process (DBWn) — DBIAD](https://docs.oracle.com/en/database/oracle/oracle-database/26/dbiad/db_DBWn.html)
- [Checkpoint Process (CKPT) — DBIAD](https://docs.oracle.com/en/database/oracle/oracle-database/26/dbiad/db_CKPT.html)
- [Process Architecture (11g, still the clearest WAL description) — Oracle Database Concepts](https://docs.oracle.com/cd/B28359_01/server.111/b28318/process.htm) — WAL rule, fast commit, checkpoint definition.
- [CREATE TABLESPACE — Oracle Database SQL Language Reference](https://docs.oracle.com/en/database/oracle/oracle-database/26/sqlrf/CREATE-TABLESPACE.html) — undo tablespace restrictions, extent-management clauses.
- [ORA-01555 snapshot too old — Oracle Database Error Messages](https://docs.oracle.com/en/error-help/db/ora-01555)

Internals references (secondary; used for record layout detail not in the
public Concepts/Administrator's Guide):

- [Redo — Julian Dyke, Oracle Internals](http://juliandyke.com/Internals/Redo/Redo.php) — redo block/record/change-vector headers, RBA, VLD flags.
- [Redo Log In-depth (PDF)](https://dbametrix.com/download/Redo-Log-In-depth.pdf) — checkpoint RBA, redo record fields.
- Jonathan Lewis, *Oracle Core* / Oracle Scratchpad — cited via [Oracle Core mechanisms seminar note](https://learn.oracle.com/pls/web_prod-plq-dad/view_pdf?c_org_id=54&c_lang=RO&c_id=D80321_1935042) for SCN/undo/space-management background; the *Oracle Internals* book by Bob Bryla is the other standard reference for block/segment internals, though no chapter was fetched verbatim for this draft — block-header/ITL claims below are grounded in the Concepts pages above.

> Note on 23ai vs. 26ai: the Concepts/Admin pages above are the 26ai
> ("Oracle AI Database") editions; the storage/logging/transaction model
> described is unchanged from 23ai for everything in this document. Where a
> 23ai-specific page exists (Managing Tablespaces) it was used directly.

---

## Overview

### What Oracle actually is, architecturally

Oracle is a **single-writer-per-block, multi-process** system built around
four invariants this clone must preserve in spirit even where it simplifies
the mechanism:

1. **WAL first.** No data block is written to disk before the redo describing
   that change is durable. Commit durability = redo on disk, not data on
   disk ("fast commit"). See [Process Architecture](https://docs.oracle.com/cd/B28359_01/server.111/b28318/process.htm) and [Managing the Redo Log](https://docs.oracle.com/en/database/oracle/oracle-database/26/admin/managing-the-redo-log.html).
2. **SCN is the only clock.** Every change, commit, block header, file
   header, and control-file record is ordered by a monotonically increasing
   System Change Number. Read consistency is "state as of SCN *S*", not
   "state as of wall-clock time". See [Transactions](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/transactions.html).
3. **Undo is the before-image store.** Rollback, crash recovery of
   uncommitted work, and read consistency are all served by the same undo
   records. See [Data Concurrency and Consistency](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/data-concurrency-and-consistency.html) and [Managing Undo](https://docs.oracle.com/en/database/oracle/oracle-database/26/admin/managing-undo.html).
4. **Storage is logical, layered.** OS file → data file → block → extent →
   segment → tablespace. The data dictionary (itself stored in segments in
   `SYSTEM`) describes all of it; locally-managed tablespaces additionally
   keep bitmaps *in the file header* so allocation does not recurse into the
   dictionary. See [Logical Storage Structures](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/logical-storage-structures.html).

### Clone scope decisions (apply to all four subsystems)

| Decision | Rationale |
|---|---|
| Single host, single instance, no RAC | No redo threads > 1, no SCN wrapping coordination across instances, no cache fusion. One `LGWR`-equivalent and one `DBWn`-equivalent. |
| Plain files, no ASM | Data files are ordinary files under a database home directory. OMF-style naming optional; explicit paths stored in the catalog. |
| 8 KB blocks, fixed | `DB_BLOCK_SIZE` is immutable after creation in Oracle ([Logical Storage Structures](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/logical-storage-structures.html)); fixing 8 KB removes a whole dimension. Per-tablespace block sizes: not supported. |
| Locally managed, uniform extents only | ASSM bitmaps + uniform extent size is the modern default and avoids recursive dictionary-managed allocation. MSSM free lists and dictionary-managed tablespaces: out of scope (see Open Questions). |
| In-memory catalog + write-ahead redo for catalog changes | The data dictionary is the system of record for tablespaces/segments, but the clone keeps it as Rust structs persisted via redo + periodic checkpoint snapshot (see §4), not as heap-organized tables scanned by SQL. `SYS` tables/views are emulated at the SQL layer. |
| One active undo tablespace, automatic undo management only | Matches 23ai default. Manual rollback segments: not supported. |
| ARCHIVELOG: NOARCHIVELOG first, archive mode later | Circular reuse of 2+ redo groups is enough for crash recovery; archiving is a follow-on. |
| No block-level checksums initially; add later if corruption tests need it | Oracle computes checksums when `DB_BLOCK_CHECKSUM=TYPICAL` ([Managing the Redo Log](https://docs.oracle.com/en/database/oracle/oracle-database/26/admin/managing-the-redo-log.html)); deferred, not forgotten. |

### Proposed module layout (Rust)

```
src/
  storage/      block, extent, segment, file header, bitmap (ASSM), cache (buffer pool)
  redo/         redo record/change-vector encoding, log buffer, LGWR task, log groups
  undo/         undo records, undo segments, transaction tables, read-consistency reconstruction
  txn/          SCN allocation, transaction table, commit/rollback, lock/ITL-equivalent
  tablespace/   catalog of tablespaces/data files, create/alter/drop, online/offline
  recovery/     crash recovery: redo replay + undo rollback, checkpoint handling
```

Shared core types: `Scn(u64)`, `Rba { seq: u32, block: u32, offset: u32 }` (or a
flattened `u64` LSN — see §2), `Dba { file: u16, block: u32 }`, `Xid { usn: u16, slot: u16, seq: u32 }` (undo segment number / slot / sequence — cf. `V$TRANSACTION_TABLE` in [Oracle Database Reference](https://docs.oracle.com/en/database/oracle/oracle-database/26/refrn/V-TRANSACTION_TABLE.html)).

---

## 1. Storage manager

### 1a. How Oracle implements it

**Hierarchy.** From finest to coarsest: data block (smallest I/O unit, e.g.
2 KB/8 KB/16 KB — fixed per database, set by `DB_BLOCK_SIZE`) → extent
(logically contiguous blocks, always within one data file) → segment (all
extents for one object: one table, one index, one LOB, one undo segment)
→ tablespace (one or more segments, one or more data files; a segment
belongs to exactly one tablespace, but its extents may span the
tablespace's files). Source: [Logical Storage Structures](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/logical-storage-structures.html).

**Data block format.** Every block has a header, row directory, free space,
and row data, filled bottom-up. The header carries the block's SCN, a
transaction count, and the **interested transaction list (ITL)** — entries
for transactions that have locked rows in the block; the ITL points into
the undo segment's transaction table. Index blocks use a different layout
(branch/leaf, key + rowid). Source: [Logical Storage Structures](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/logical-storage-structures.html) and [Data Concurrency and Consistency](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/data-concurrency-and-consistency.html).

**Space management.** Two generations:

- *Dictionary-managed* (legacy): extent allocation queries/updates
  dictionary tables — recursive SQL, serialized, can recurse into undo.
  Deprecated; do not emulate.
- *Locally managed* (default): a bitmap in each data file's header tracks
  free/used block groups (1 = used, 0 = free); adjacent free space is
  found without coalescing. Within a locally managed tablespace, segments
  use **ASSM** (per-block bitmaps in the segment, `PCTFREE` is the only
  real tuning knob) or legacy **MSSM** (free-list linked lists).
  Uniform extents (default 1 MB) or autoallocate (Oracle picks sizes).
  Source: [Logical Storage Structures](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/logical-storage-structures.html).

**Lifecycle.** Segment creation allocates an initial extent; the first
block of a segment holds an extent directory. Growth allocates incremental
extents from the tablespace bitmap; blocks past the **high-water mark
(HWM)** are unformatted. Extents of user segments are *not* returned on
`DELETE` — only `DROP` (or `DBMS_SPACE_ADMIN`) frees them. Undo segments
do shrink periodically under `OPTIMAL`/automatic undo. Source: [Logical Storage Structures](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/logical-storage-structures.html).

**Buffer cache.** Server processes read/write blocks through the SGA
buffer cache; dirty buffers are written by `DBWn` (cold, dirty, LRU-based,
multiblock writes). Source: [Database Writer Process (DBWn)](https://docs.oracle.com/en/database/oracle/oracle-database/26/dbiad/db_DBWn.html).

### 1b. Rust design guidance

- **Block representation.** `struct Block { header: BlockHeader, body: Box<[u8; 8192]> }` (or a `Vec<u8>` of fixed size). `BlockHeader { scn: Scn, dba: Dba, flags, free_space_offset, row_dir_offset, itl: SmallVec<ItlEntry> }`. Keep row encoding simple: fixed header + variable-length rows with a row directory, mirroring Oracle's bottom-up layout so `PCTFREE` semantics are real, not faked. Index blocks: separate `IndexBlock` type (B-tree leaf/branch) — do not shoehorn into table-block format.
- **Extent/segment allocation.** `Tablespace` owns `Vec<DataFile>`; each `DataFile` has a `bitmap: Vec<u64>` in its header region (persisted), one bit per block-group (start: 1 bit/block for simplicity; 1 bit per 8 blocks is a later optimization). `alloc_extent(ts, nblocks) -> Result<Dba, ORA-1650-like>` scans bitmaps, marks bits, writes a redo record *before* marking the in-memory bitmap dirty (WAL applies to metadata too). Uniform extent size: one `extent_blocks` field per tablespace (default 128 blocks = 1 MB at 8 KB).
- **Concurrency.** A single `RwLock<BufferPool>` is acceptable for M9–M11 correctness; upgrade path: shard by `Dba` hash into `DashMap`-style lock striping, with a per-buffer latch (`Mutex` per frame) exactly like Oracle's buffer latching. Do **not** hold the pool lock across I/O. `DBWn` equivalent = a background task that periodically flushes dirty frames (LRU-ordered), gated by the WAL check in §2.
- **On-disk format.** Invent a clean clone format, do not clone Oracle's proprietary block encoding unless a milestone requires reading real files: 8 KB blocks, 1-block file header (magic, db id, file number, block size, checkpoint SCN/RBA, bitmap, extent-size), then data blocks. Document the format in `docs/` when implemented. Rationale: byte-compat with Oracle blocks would buy nothing for `sqlplus` protocol parity (M9) and would import decades of format quirks.
- **Simplify, stay compatible.** ASSM only (segment-level free bitmap, `PCTFREE` honored); no MSSM free lists, no dictionary-managed, no autoallocate variable extents, no compression, no HWM shrink except undo. `DELETE` does not free extents — matches Oracle and is easy.

---

## 2. Logging (redo, undo, write-ahead logging)

### 2a. How Oracle implements it

**Redo.** A redo record (entry) is a group of **change vectors**, each
describing one change to one block (data, undo, or transaction table).
Records are buffered in the circular redo log buffer (SGA), then `LGWR`
writes them sequentially to the current online redo log group; groups are
written circularly, ≥2 groups so one can be archived while another is
written. Multiplexing writes the same entries to all members of a group.
On `COMMIT`, LGWR writes the commit record (with the transaction's SCN)
and all prior redo for that transaction to disk *before* acknowledging
the commit — the "fast commit" / atomicity point. Redo may hit disk
before commit (buffer full, other commits, 3-second timer, 1/3-full
threshold, `DBWn` demand); uncommitted redo is harmless because recovery
rolls it back via undo. Source: [Managing the Redo Log](https://docs.oracle.com/en/database/oracle/oracle-database/26/admin/managing-the-redo-log.html), [Log Writer Process (LGWR)](https://docs.oracle.com/en/database/oracle/oracle-database/26/dbiad/db_LGWR.html), [Process Architecture](https://docs.oracle.com/cd/B28359_01/server.111/b28318/process.htm).

**Redo record layout (internals).** Fixed-size redo blocks (512 B typical);
each redo block has a small header; each record has a header with thread,
**RBA** (`<seq>.<block>.<offset>`), length, VLD flags (valid / commit /
dependent / SCN marks), SCN, timestamp; then change vectors, each with a
change header (type, class, file, DBA, SCN, sequence, operation) plus
element-length/element lists. Source: [Redo — Julian Dyke](http://juliandyke.com/Internals/Redo/Redo.php), [Redo Log In-depth](https://dbametrix.com/download/Redo-Log-In-depth.pdf).

**WAL rule.** Before `DBWn` writes a dirty buffer, all redo for changes to
that buffer must already be on disk; `DBWn` signals `LGWR` and waits if
not. This single rule is what makes crash recovery possible. Source: [Process Architecture](https://docs.oracle.com/cd/B28359_01/server.111/b28318/process.htm).

**Checkpoint.** A checkpoint is a position in the redo stream before which
all changes are on disk (defined by the oldest dirty buffer). `CKPT`
triggers `DBWn` and then updates data file headers and the control file
with the checkpoint SCN/RBA; recovery starts from there. Incremental
checkpoints advance the marker gradually. Sources: [Checkpoint Process (CKPT)](https://docs.oracle.com/en/database/oracle/oracle-database/26/dbiad/db_CKPT.html), [Process Architecture](https://docs.oracle.com/cd/B28359_01/server.111/b28318/process.htm).

**Undo (as logging).** Before modifying data, Oracle copies the before-image
into an undo segment (in the undo tablespace) and writes redo for the undo
block itself, so undo is itself protected. Undo serves three purposes:
rollback of uncommitted transactions, recovery rollback, and read
consistency. Undo is circular — old undo is overwritten; a reader needing
overwritten undo gets `ORA-01555 snapshot too old`. Sources: [Managing Undo](https://docs.oracle.com/en/database/oracle/oracle-database/26/admin/managing-undo.html), [Data Concurrency and Consistency](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/data-concurrency-and-consistency.html), [ORA-01555](https://docs.oracle.com/en/error-help/db/ora-01555).

### 2b. Rust design guidance

- **LSN, not RBA.** Use a single monotonically increasing `u64` LSN for the log (sequence = LSN / group_size, offset = LSN % group_size, derived). Keep `Rba` as a display type only. This preserves ordering semantics without Oracle's three-part addressing.
- **Redo record.** `struct RedoRecord { lsn, scn: Option<Scn>, kind: RecordKind, vectors: Vec<ChangeVector> }`, `ChangeVector { dba: Dba, op: ChangeOp, before/after bytes or row-level delta }`. Start with **physical** vectors (before/after block fragments) — simpler and sufficient for replay; logical row-level redo is a later optimization. Commit records are a distinct `kind` carrying the commit SCN.
- **Log buffer + LGWR task.** `RedoLogBuffer`: a `Mutex<VecDeque<RedoRecord>>` + `Notify`/`Condvar`. A dedicated `tokio::task` (or std thread — std thread is closer to Oracle's process model and avoids async complexity in the durability path; decide once, document it) drains the buffer, appends to the current log group file, `fsync`s, then notifies waiters. `commit()` = append commit record → wait for LGWR to fsync past it → return. Group commit: LGWR should batch all records queued during one fsync, matching Oracle's piggybacking ([Process Architecture](https://docs.oracle.com/cd/B28359_01/server.111/b28318/process.htm)).
- **WAL enforcement.** Every buffer-pool mutation path takes a `RedoGuard`: append redo, mark buffer dirty with `last_lsn`, release. `DBWn` flush task refuses to write a frame whose `last_lsn > flushed_lsn`; it calls `lgwr.flush_up_to(last_lsn)` and waits. Put this check in one function (`write_buffer`) so it cannot be bypassed.
- **Undo records.** `UndoRecord { xid, undo_next: Option<Uba>, before_image, scn, sql_redo/undo payload }` chained newest-first per transaction. Write undo *before* applying the data change, and redo the undo write too (redo of undo). Undo blocks live in undo segments (§3, §4).
- **On-disk.** Log groups = plain files (`redo01.log` …), preallocated, fixed size, circular. Header block: magic, thread=1, sequence, first/last SCN. No multiplexing initially (single member per group); add member replication only if a test needs it. `fsync` after every LGWR batch; `fdatasync` is acceptable on Linux.
- **Simplify.** NOARCHIVELOG first: reuse a group when all its redo is checkpointed past. No archive process, no standby, no Flashback Database. Undo retention: honor `UNDO_RETENTION` as a *best-effort* floor (Oracle's is best-effort too), and raise `ORA-01555` when undo needed for a read snapshot has been overwritten — that error is observable at the SQL surface and cheap to implement once undo is circular.

---

## 3. Transaction management

### 3a. How Oracle implements it

**SCN.** A logical timestamp. Every transaction gets an SCN when it
modifies data (written into its undo) and a commit SCN at commit. SCNs
are also stamped on block headers, file headers, and control-file
records. SCN allocation is serialized (in single-instance, by the
instance) and gap-tolerant — SCNs need only be unique and ordered.
Source: [Transactions](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/transactions.html).

**Transaction binding & ITL.** On first DML, a transaction binds to an
undo segment (and its transaction table) in the current undo tablespace.
Locking rows adds an ITL entry in each affected block header; the ITL
points at the transaction-table entry, which records start SCN, status,
and undo chain head. Source: [Data Concurrency and Consistency](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/data-concurrency-and-consistency.html).

**Commit / rollback.** Commit: assign commit SCN, write commit redo,
LGWR flush, acknowledge (data buffers flush lazily). Rollback: walk the
transaction's undo chain, applying before-images, generating redo for
each undo application. DDL historically auto-commits (with exceptions);
in 23ai, `DDL` in a transaction is supported in some cases — the clone
should follow the SQL surface behavior already established by M1–M10 and
document deviations. Source: [Transactions](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/transactions.html).

**Read consistency.** A query reads as of its start SCN. For each block,
if ITL shows uncommitted or later-committed changes, the reader
reconstructs the as-of-SCN version by following undo chains. Readers do
not block writers; writers do not block readers (except row locks for
writers). Source: [Data Concurrency and Consistency](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/data-concurrency-and-consistency.html).

**Savepoints.** Named markers in the undo chain; rollback to a savepoint
walks the chain back to the marker. Source: [Transactions](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/transactions.html).

### 3b. Rust design guidance

- **SCN allocator.** `struct ScnAllocator { current: AtomicU64 }` in a `Mutex` (allocation must be serialized to guarantee uniqueness/ordering; `fetch_add` on `AtomicU64` suffices). Persist `current` in the control file / checkpoint snapshot; on recovery, set it to `max(persisted, max redo SCN + 1)`. Never reuse.
- **Transaction state.** `struct Transaction { xid: Xid, start_scn, state: Active|Committed|RolledBack, undo_head: Option<Uba>, savepoints: Vec<(String, Uba)> }`, held in a `DashMap`-equivalent or `Mutex<HashMap<SessionId, Transaction>>`. One active transaction per session (autocommit = implicit begin/commit per statement).
- **Locking.** Row-level locks via ITL-equivalent entries in block headers (keep the concept, simplify the encoding: `ItlEntry { xid, state, lock_count }`). Writer–writer conflicts: block with `ORA-00054`-style resource-busy or wait with a timeout — pick blocking-with-timeout first (simpler, matches default `LOCK_WAIT` behavior closely enough). Deadlock detection: later; document as missing.
- **Commit path.** `commit(session)`: allocate commit SCN → append commit redo record → `lgwr.flush_up_to(lsn)` → mark transaction committed, release ITL entries → return. Data buffers are *not* flushed here. This is the single most important correctness property; unit-test it by killing the process mid-commit and recovering.
- **Rollback path.** Walk undo chain from `undo_head`, applying before-images through the same buffer-pool mutation path as DML (so redo is generated for the rollback itself), then release ITLs. Savepoint rollback = same walk, stop at marker.
- **Read consistency.** Every query captures `read_scn = current_scn()` at statement start. Block reads check ITL: if the block's latest version is newer than `read_scn` and the modifying transaction committed after `read_scn` (or is still active), reconstruct by walking undo. Cache reconstructed blocks per-statement only (Oracle does not cache CR versions in the buffer cache either). If the needed undo chain head has been overwritten (undo block reused), return `ORA-01555`.
- **Simplify.** No distributed transactions, no XA, no serializable isolation (READ COMMITTED only, plus `SERIALIZABLE` approximated by statement-level snapshot + error on conflict — flag as approximate). No statement-level read-only / `READ ONLY` tablespace interplay beyond §4. Autocommit DDL semantics: match what M1–M10 already do; do not redesign here.

---

## 4. Tablespace management

### 4a. How Oracle implements it

**Roles.** `SYSTEM` (data dictionary, `SYS` schema, compiled objects;
created first; cannot be dropped/renamed/offlined) and `SYSAUX`
(auxiliary: AWR, Oracle Text, most feature schemas; cannot be
dropped/renamed). Plus: one or more **undo tablespaces** (automatic undo
management; exactly one active per instance; no user objects allowed),
**temporary** tablespaces (sort/hash workspace, no redo, no undo), and
user permanent tablespaces (e.g. `USERS`). Sources: [Managing Tablespaces](https://docs.oracle.com/en/database/oracle/oracle-database/23/admin/managing-tablespaces.html), [Managing Database Storage Structures](https://docs.oracle.com/en/database/oracle/oracle-database/19/admqs/managing-database-storage-structures.html), [Logical Storage Structures](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/logical-storage-structures.html).

**Lifecycle & states.** `CREATE TABLESPACE` (with `DATAFILE`, extent
management, `LOGGING`/`NOLOGGING`, `AUTOEXTEND`), `ALTER TABLESPACE`
(add/resize data files, online/offline, read-only), `DROP TABLESPACE`
(only with no active segments). Online/offline is per-tablespace; taking
one offline does not stop the instance (except `SYSTEM`, undo, and
temporary tablespaces cannot go offline). Read-only requires online,
non-undo, non-SYSTEM, non-temp. Source: [Managing Tablespaces](https://docs.oracle.com/en/database/oracle/oracle-database/23/admin/managing-tablespaces.html).

**Metadata home.** Tablespace/file/segment metadata lives in the data
dictionary (in `SYSTEM`); locally managed tablespaces keep *allocation*
bitmaps in file headers so allocation doesn't recurse into the
dictionary. Control file records file inventory and checkpoints.
Sources: [Logical Storage Structures](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/logical-storage-structures.html), [Managing Database Storage Structures](https://docs.oracle.com/en/database/oracle/oracle-database/19/admqs/managing-database-storage-structures.html).

### 4b. Rust design guidance

- **Catalog model.** In-memory `TablespaceCatalog` (behind one `RwLock`):
  ```rust
  struct Tablespace { name: String, kind: Permanent|Undo|Temporary,
      status: Online|Offline|ReadOnly, extent_blocks: u32,
      files: Vec<DataFile>, default_pctfree, logging: bool }
  struct DataFile { path: PathBuf, file_no: u16, size_blocks: u32,
      autoextend: Option<Autoextend>, header: FileHeader }
  ```
  Persist by (a) redo records for every catalog mutation and (b) a
  checkpoint snapshot file (`control` equivalent: db id, creation SCN,
  file inventory, checkpoint SCN/RBA, tablespace list). On startup:
  load snapshot, replay redo after checkpoint. This mirrors Oracle's
  control-file + redo model without making the dictionary self-referential
  at the storage layer.
- **Bootstrap.** `CREATE DATABASE` equivalent creates `SYSTEM`, `SYSAUX`,
  `UNDOTBS1`, `TEMP`, `USERS` in that order, with the data-dictionary
  tables installed into `SYSTEM` segments. Until the SQL-layer dictionary
  views exist, the catalog above is authoritative; `DBA_TABLESPACES` /
  `DBA_DATA_FILES` are generated views over it.
- **Operations.** Implement `CREATE/ALTER/DROP TABLESPACE` as catalog
  mutations wrapped in the same redo+WAL path as DML (catalog changes
  must survive crash). Enforce the restrictions from [Managing Tablespaces](https://docs.oracle.com/en/database/oracle/oracle-database/23/admin/managing-tablespaces.html): no drop/rename/offline of `SYSTEM`/`SYSAUX`; no offline of undo/temp; undo tablespaces accept only data files + local AUTOALLOCATE-style extent management (clone: uniform); no user objects in undo tablespaces; exactly one active undo tablespace (switching = new milestone).
- **Autoextend.** On extent allocation failure, grow the file by
  `next` (up to `maxsize`) if permitted, else `ORA-1650`-equivalent
  ("unable to allocate extent"). Check on every allocation, not only at
  `CREATE`.
- **Simplify.** No bigfile/smallfile distinction (one file per data file,
  file number = identity). No ASM, no Oracle Managed Files path generation
  (accept explicit paths; generate `db_home/data/<name>.dbf` defaults).
  No `NOLOGGING` initially (accept the clause, treat as `LOGGING` with a
  warning — flag as a known deviation). Temporary tablespaces: real
  files, but no redo/undo for temp segments (matches Oracle).

---

## 5. Cross-cutting: how the four subsystems interact

### Redo / undo flow for one DML statement

1. Session begins (implicitly) a transaction; on first DML it binds an
   `Xid` to an undo segment in the active undo tablespace (§3, §4).
2. Executor fetches the target block from the buffer pool (§1), latches it.
3. Before changing the row, write an **undo record** (before-image) into
   the undo segment; append **redo for the undo block**; mark undo block dirty.
4. Apply the change to the data block; append **redo for the data block**;
   mark dirty. Add/refresh the ITL entry (§1, §3).
5. On `COMMIT`: allocate commit SCN, append commit redo, LGWR fsyncs,
   acknowledge (§2, §3). Data blocks stay dirty in cache until `DBWn`.
6. `DBWn` flushes dirty frames only after their `last_lsn` is durable
   (WAL, §2). `CKPT` periodically records the checkpoint SCN/RBA in file
   headers + control snapshot (§2, §4).

### Commit path (the durability contract)

```
COMMIT ──► ScnAllocator.next() ──► RedoBuffer.append(Commit{scn})
        ──► LGWR.flush_up_to(lsn)  [fsync, group commit]
        ──► acknowledge to client; release ITLs; (buffers still dirty)
```

Anything before the fsync is not durable; anything after is. Tests must
kill -9 the process at each step and verify recovery (§6).

### Recovery (crash, instance restart)

1. Load control snapshot → find checkpoint SCN/RBA (§4, §2).
2. **Redo pass (analysis + redo):** scan online redo groups from the
   checkpoint; replay change vectors into the buffer pool / data files
   (idempotent — vectors carry the block SCN; skip if block already ≥
   vector SCN). Collect active transactions from redo + transaction
   tables.
3. **Undo pass:** for each transaction with no commit record, walk its
   undo chain applying before-images (generating redo, as in normal
   rollback) — this is "transaction recovery". Undo records written
   during recovery are themselves redo-logged (§2, §3).
4. Open tablespaces, re-derive catalog from snapshot + redo, resume SCN
   allocator above the maximum seen.
5. No media recovery (lost data file) in scope: a missing/corrupt data
   file is a fatal startup error, not a recoverable state (no backups,
   NOARCHIVELOG). Document this plainly; media recovery is a future
   milestone requiring ARCHIVELOG + backups.

### Read path under concurrency

Query captures `read_scn` (§3). Buffer-pool fetch (§1) checks the block
header SCN + ITL; if the block contains versions newer than `read_scn`,
reconstruct from undo (§2, §3). Writers never wait for readers;
readers never wait for writers. This is why undo must be retained at
least `UNDO_RETENTION` and why `ORA-01555` exists.

---

## 6. Open questions / simplifications (explicitly deferred)

1. **Byte-compatible on-disk formats?** This design chooses clean clone
   formats. If a milestone needs to read real Oracle `.dbf`/redo files
   (e.g. import via a real dump), §1/§2 formats must be revisited —
   Dyke's redo layout ([Redo — Julian Dyke](http://juliandyke.com/Internals/Redo/Redo.php)) and Bryla's block chapters would become primary.
2. **Async vs. std threads for LGWR/DBWn.** Std threads match Oracle's
   process model and simplify fsync/wait semantics; `tokio` matches the
   rest of the server if it is async. Decide before implementing §2;
   record the decision here.
3. **DDL in transactions (23ai).** 23ai relaxed some DDL auto-commit
   rules; the clone's current M1–M10 behavior should be audited against
   the 23ai SQL Reference before §3's commit rules are finalized.
4. **Deadlock detection, `SERIALIZABLE`, statement-level flashback,
   `NOLOGGING`, bigfile tablespaces, dictionary-managed/MSSM,
   ARCHIVELOG, multiplexed redo, block checksums, media recovery.**
   All deferred; each is a named follow-on, not an oversight.
5. **Undo segment sizing / `OPTIMAL`.** Clone starts with fixed-size
   undo segments and circular reuse by block; `UNDO_RETENTION` is
   best-effort. Tune only if `ORA-01555` appears in realistic tests.
6. **Data dictionary as real heap tables.** The catalog-in-memory +
   redo approach (§4) is a deliberate simplification. Promoting
   dictionary tables to ordinary segments (so `SELECT` on `SYS.*` reads
   real blocks) is the known end-state; it requires the executor to
   handle recursive reads carefully — the exact problem locally-managed
   bitmaps exist to avoid ([Logical Storage Structures](https://docs.oracle.com/en/database/oracle/oracle-database/26/cncpt/logical-storage-structures.html)).
