# Oracle Rust Clone

See the [engineering history, performance results and next steps](oracle-rust-engineering-history.md).

Rust SQL and PL/SQL engine with a volatile local session, optional standalone JSON persistence and a durable multi-session primary and standby service. Build and run a local SQL session from the project root.

```sh
cargo build --release
./target/release/oracle --sql <<'SQL'
CREATE TABLE items (id NUMBER PRIMARY KEY, label VARCHAR2(20))
INSERT INTO items VALUES (1, 'alpha'), (2, 'beta')
SELECT * FROM items ORDER BY id
SQL
```

Each line is a complete statement. EOF closes the session. **The default database is volatile.** Restarting loses all changes, including committed rows. Use `-d work/dbms-data` to reopen the previous default directory or `-d DIR` for another persistent database. The TNS listener remains the default without `--sql`. It answers CONNECT only. SQL*Plus interoperability remains open.

The local shell autocommits DML outside a transaction. Send `BEGIN`,
`BEGIN TRANSACTION` or `START TRANSACTION` on its own line to start a
snapshot. Use `SAVEPOINT name` and `ROLLBACK TO name` inside it. A second
start returns ORA-01453 and preserves the first snapshot. `COMMIT` or
`ROLLBACK` ends the transaction. Closing the shell discards unfinished
changes. With `-d DIR`, table writes in an explicit transaction are
deferred until commit. Use the HA service for replicated crash recovery.
A complete `BEGIN ... END;` block on one line runs as PL/SQL.

While foreign keys are present in the local catalog, a parent change
that would leave an orphan fails at autocommit or explicit `COMMIT`
with `ORA-02291`. A rejected reference check leaves the transaction open.
Repair the child rows and commit again, or use `ROLLBACK`.
The standalone `-d` store now persists declared keys, checks and defaults.
A schema edit that leaves a key pointing to a missing column is rejected,
including on an empty child. The shell and listener stop on invalid input
before processing SQL. Rust callers must handle the result of `Store::load`.
Use `Server::try_new` to handle a startup failure without a panic.

Back up existing directories before upgrading. The reader accepts legacy
three- and four-field column records. It cannot recover constraints and
defaults omitted by old writers. Recreate those declarations from the
original schema and check the data. A subsequent write upgrades the file.
Do not open upgraded files with an older binary. On Linux, a standalone
store takes an exclusive directory lock before loading. Each publication
syncs a new `db.json.next`, atomically replaces `db.json`, and syncs the
directory before acknowledgement. Recovery uses `db.json` and discards
abandoned staging on the next successful write. A publication error
terminates the CLI session. If the failure followed rename, the outcome
is uncertain. Read the recovered state before retrying the transaction.

Use a local filesystem that honors directory locks, atomic rename
and file and directory synchronization. Leave the directory in place
while a store has it open. Standalone uses one snapshot of the entire
catalog per write. Use HA for replicated recovery and failover.

Numeric literals use signed 64-bit integer magnitudes or finite binary64
decimals and exponents. The lexer rejects malformed literals and out-of-range
values before executing a statement. Use single quotes for UTF-8 strings and
double quotes for UTF-8 identifiers. The lexer change does not repair values
stored by earlier binaries. Reconcile affected records with their source.

## Native execution

The execution target is Linux x86-64 with executable anonymous mappings enabled.
The parser, optimizer and binder inspect syntax before execution. The JIT publishes
read-only executable code after emission. Numeric kernels use unboxed x86-64
instructions. General scalar code, procedural branches, statement entry points,
relational pipelines, set operations and mutation loops use generated calls into
typed Rust runtime operations. The runtime provides storage, joins, aggregates,
sorting, builtins, cursor state, transaction control and recovery. Simple catalog
commands use one generated call per command family. A JIT failure cannot switch
to an interpreter or replay a partially executed block.

The [native mutation loop](oracle-rust-benchmarks.md#native-mutation-loop-2026-12-28)
processes one candidate per generated call. UPDATE reuses the original
row for the filter and all SET expressions. INSERT validates the new
row against existing rows and its validated prefix. DELETE retains
source positions until the scan succeeds. Empty scans return on entry.

To inspect generated-code returns, enable tracing when starting a new process.

```sh
ORACLE_SQL_TRACE=1 ORACLE_PLSQL_TRACE=1 ./target/release/oracle --sql --memory < tests/fixtures/native-expr.sql
ORACLE_SQL_TRACE=1 ./target/release/oracle --sql --memory < tests/fixtures/mutations.sql
```

Trace lines go to stderr after native calls return. Leave tracing off for timings.
See [throughput and benchmark conditions](oracle-rust-benchmarks.md) and
[PL/SQL coverage](oracle-rust-plsql-gaps.md).

## Durable transactions and automatic failover

Use a private directory on a persistent Linux filesystem shared by both members of the same host. Each member keeps its own resident database. Start member 0, wait for its primary message, then start member 1 in a second terminal. Choose CPUs and memory nodes available on your machine. In Docker, bind the same directory into both containers and use the one-node cpusets shown below with automatic placement.

```sh
mkdir -m 700 work/cluster
target/release/oracle --ha work/cluster --member 0 --numa node:0
target/release/oracle --ha work/cluster --member 1 --numa node:1
```

Use another terminal for each client. The same Unix socket follows the primary.

```sh
target/release/oracle --connect work/cluster <<'SQL'
STATUS
CREATE TABLE accounts (id INT PRIMARY KEY, balance INT CHECK (balance >= 0))
INSERT INTO accounts VALUES (1,100),(2,100)
BEGIN
UPDATE accounts SET balance=balance-25 WHERE id=1
UPDATE accounts SET balance=balance+25 WHERE id=2
COMMIT
SELECT * FROM accounts ORDER BY id
SQL
```

- One statement per line, up to 16 MiB including newline. Statements autocommit outside `BEGIN`. Inside a transaction, `SAVEPOINT name`, `ROLLBACK TO name`, `ROLLBACK` and `COMMIT` operate on the session's private version. Disconnect discards an open transaction without a submitted commit. A complete queued autocommit request can still publish after disconnect. A SQL error aborts the transaction. Use `ROLLBACK` to clear the error. HA sequences share the same transaction boundary, including last value. This differs from Oracle sequences and Oracle's implicit DDL commits.
- Readers use a stable snapshot and can read the last committed generation during publication. Standalone autocommit INSERT, UPDATE, DELETE and MERGE statements and writing batches queue in arrival order at writer admission. Each takes a fresh snapshot when its turn starts. A slow write can delay every following writer. The turn ends before socket output or a shared-memory acknowledgement.
- Explicit transactions retain their original snapshot. They join the writer queue at commit. Other statements with side effects, including sequence changes from a SELECT, also join at publication. A stale writer receives ORA-08177 even for changes to different tables. Retry the whole transaction only on a definite abort. A disconnect leaves the outcome uncertain. The existing SQL subset and constraint checks apply. Parent references are rechecked at commit.
- The writer syncs changed data and the typed catalog to both `copy0` and `copy1`, then atomically publishes and syncs `CURRENT` before acknowledging. Both copies share a device unless mounted separately. Reserve RAM for private table copies and serialization. A first write to a shared table still copies it in memory.
- For a full image of at least 32 KiB, a pure append can reuse the unchanged base. The writer compares the schema and previous rows, then writes one cumulative suffix up to a quarter of the base size. A larger suffix, an edit to earlier rows or a schema change writes a new full image. Base and suffix each have two alternating slots. Recovery validates each component against the catalog and can use either replica independently.
- **Upgrade both members together.** Take a full backup and stop the old members before opening the database with the new binary. It reads older `OR01` databases. A catalog with any suffix uses `OR02`, which older binaries reject. A backup made by this binary creates an independent full `OR01` image. Keep the whole directory together and do not edit the files.
- The standby refreshes from committed storage on a 25 ms polling interval. After losing a process, the survivor takes the kernel writer lock and reconciles the published generation before listening. Restart a dead member with its prior ID to rejoin. After both exit, either can recover first. Reconnect after a lost connection and check business keys before replaying any writes. A lost commit response can mean the commit already succeeded.
- Use trusted local clients, a directory accessible only to the service account and a filesystem with reliable file locks, atomic rename and fsync. No network election, host redundancy, recovery from destroyed shared storage or protection against a hung writer. The shared commit marker is required for recovery. A corrupt replica can be read from the other copy. Restore damaged storage before relying on redundancy again. Both copies failing validation stops startup.

### Shared local replies on Linux

Use this for a client that reads large responses in place or repeatedly
writes them to a regular file. **For pipes, prefer the normal client.**
Its Linux splice path was faster in the [live comparison](oracle-rust-benchmarks.md#native-shared-reply-service-2026-12-27).

For repeated large responses on a trusted local connection, set
`ORACLE_SHARED_REPLY_BYTES=2097152` on **both** HA members before
startup. This example reserves a 2 MiB reply slot per participating
connection. Existing socket clients continue using the ordinary stream.
In the [in-place Rust client comparison](oracle-rust-benchmarks.md#shared-memory-between-client-and-service),
a 2 MiB slot reduced median paired latency by 33–66% on 96 KB to
1.54 MB replies against a reused socket buffer. A 512 KiB slot keeps
the largest of these on the stream. Size the slot for the expected
reply distribution and number of concurrent clients.

```sh
target/release/oracle --connect work/cluster --shared-replies
target/release/oracle --connect work/cluster --shared-replies --batch-workers 4 < workload.sql
```

The option requires a successful handshake before submitting SQL. A
disabled or incompatible service causes the command to fail. Requests,
errors and replies smaller than 64 KiB or larger than the slot still
travel over the socket. A larger slot does not override the SQL reply
limit. The server copies completed output into one session-private
memfd. The CLI writes the read-only mapping directly to stdout and
acknowledges consumption before the server can reuse it. There is one
server copy. The client avoids allocating or reading a socket payload
buffer for those bytes. No table or query scratch is shared.

Eligible single-table SELECTs with a filter now use the same native
reply writer as prepared batches. It reads projected text from the
source row and writes into a private result string. This avoids an
owned copy of every text cell before formatting. Ordered queries can
still retain row positions. The server checks the final reply and
transaction outcome before copying the bytes into the shared slot.

The slot is visible to that client throughout the session, including
previous replies and any results of its own open transaction. Keep the
directory private. A peer can keep its own mapping after disconnect,
which can retain the pages. The client must finish consuming each
mapped reply within the socket timeout. Losing an acknowledgement
closes the session. It does not reverse a published transaction. Verify
business keys before replaying writes. Reconnect after failover to get
a new slot. Small or one-shot requests may cost more with negotiation.

For another local client, send `@shm 1\n` as the first line and receive
one byte with recvmsg and MSG_CMSG_CLOEXEC. Require `M` and exactly one
SCM_RIGHTS descriptor with no control truncation. The disabled server
answers `N` and closes. Require F_SEAL_GROW, F_SEAL_SHRINK,
F_SEAL_FUTURE_WRITE and F_SEAL_SEAL before checking the file size against
the configured range. Map it
read-only with MAP_SHARED and close the descriptor. The normal eight-byte
big-endian reply length uses bit 63 to signal a mapped payload. Clear
that bit and validate the byte count against 65536 and the mapping size.
Consume bytes starting at offset zero before sending one byte `0x06`.
Drop all references before acknowledging. A clear high bit means to
read the inline body normally without an acknowledgement. Treat an
incomplete response as a disconnect. Never retry a write blindly.

### Borrow replies in a Rust application

Use `oracle_rust::ha::SharedClient` to read the returned bytes inside
a callback. The connection negotiates the same slot as the CLI. Only
connect to a trusted server in a private directory. The constructor is
unsafe because the original publisher retains a writable mapping. It
must leave a published reply unchanged until the client acknowledges it,
including after a timeout or disconnect.

```rust
use oracle_rust::ha::{SharedClient, SharedReply};
use std::{io, path::Path, time::Duration};

/// # Safety
/// All writers must honor the shared reply protocol for this directory.
unsafe fn inspect(root: &Path) -> io::Result<()> {
    // SAFETY: the caller guarantees a trusted service and stable bytes.
    let mut db = unsafe {
        SharedClient::connect(root, 64 * 1024 * 1024, Duration::from_secs(30))?
    };
    let (mapped, size) = db.query("select * from orders", |reply| {
        (matches!(reply, SharedReply::Mapped(_)), reply.bytes().len())
    })?;
    println!("received {size} bytes, mapped={mapped}");
    Ok(())
}
```

`query` accepts one line without its newline. Use
`db.batch(4, sql, |reply| ...)` for newline-delimited SQL. Both return
the callback's result after any required ACK. Inspect the raw bytes
for SQL errors beginning with `ORA-`. The callback may run even when
the subsequent ACK fails. A transport failure can leave a write's
outcome uncertain. A panic or I/O failure closes the session.

The second constructor argument bounds inline replies. The client
retains the largest inline buffer it has needed until the session is
dropped. Mapped replies bypass this buffer. Borrowed bytes cannot leave
the callback. Copy only values needed later. The server still copies
completed output into the slot once. See the [Rust client timing and
reproduction command](oracle-rust-benchmarks.md#in-place-rust-client-2026-12-28).

### Limit concurrent HA work

Set these environment variables on **each** member before starting it.
Invalid settings fail startup before any database files are created.

| Setting | Default | Meaning |
|---|---:|---|
| `ORACLE_MAX_SESSIONS` | 64 | Maximum simultaneous local connections, at least 1 |
| `ORACLE_BATCH_THREADS` | 63 | Shared budget for additional batch threads, zero permits only single-worker batches |
| `ORACLE_IO_TIMEOUT_SECS` | 300 | Inactivity timeout per blocking socket read or write, at least 1 second |
| `ORACLE_MAX_REPLY_BYTES` | 67108864 | Maximum successful SQL payload in UTF-8 bytes per request, from 1 to 4294967295 |
| `ORACLE_SHARED_REPLY_BYTES` | 0 | Disable mapped replies at zero, or reserve 65536–16777216 bytes per negotiated connection |

A batch requesting four workers runs on its session thread plus three
reserved threads. Capacity is reserved before parsing and released when
execution finishes. Autocommit writing batches release the parser's
reservation before writer admission so waiting clients leave capacity for
other sessions. They reserve again before execution. Each batch accepts
1–64 workers. If either reservation fails, the request returns ORA-00020
before modifying data and aborts any open transaction. Issue `ROLLBACK`
before reusing that session. A full listener closes new connections and
attempts to send ORA-00018. A client may see a disconnect if it writes
during rejection.

A single statement or a whole batch may return up to 64 MiB by default.
The limit includes headers, line endings and the newlines between batch
replies. It excludes the eight-byte wire length, client-added newline,
transaction control, status and diagnostic messages. Each batch shares
one allowance across workers. If a successful result would exceed the
allowance, the primary returns ORA-04030 and discards the private writes.
In an explicit transaction, issue `ROLLBACK` before continuing. Set the
same value on both members. The embedded API has no HA reply limit.

The limit applies to returned bytes. Allow additional memory for
intermediate rows, concurrent in-progress results, the contiguous batch
response and retained snapshots. SELECT, VALUES and INSERT RETURNING
check growth while formatting. Other statement types may build their
full message before the final size check.

Each writer may also use up to ten temporary file sync threads and eleven
file handles during publication, independently of the SQL worker budget.
The writer waits for the whole group before syncing the next group.
After the last file group, it syncs both replica directories concurrently
on its first publication and whenever it creates a slot. This includes
the first commit after restart or takeover, when inactive files may
remain from an interrupted commit. Later overwrites open existing slots
without creating names. On those overwrites a fresh CURRENT.next can
sync alongside the last group of up to ten files. An existing temporary
file keeps the sequential order. Rename waits for every required sync.
The root directory still syncs after rename and before acknowledgement.

Keep both replica directories private to the service. Never replace,
rename or edit their files behind a running writer. If a helper cannot
start, the writer syncs that file itself. If opening a file or directory
hits a descriptor limit, the writer first syncs and closes pending handles
and retries that open once. A publication error stops the writer.
Inspect the recovered generation before retrying.

A socket timeout drops the session and its unfinished transaction.
A disconnected caller must verify commit status before retrying.
These settings bound threads, reply payloads and idle I/O. They do not set a query
deadline, limit total memory, or prevent a client from slowly sending
data within the timeout. Size them for the available CPU and RAM.

### Back up and restore a committed generation

Use a trusted service account. Put the backup on a separate failure domain
with reliable Linux file locks, sync and atomic no-replace rename. The parent
directory must exist. Choose fresh destination names outside the source.

```sh
target/release/oracle --backup work/cluster --to work/backup-001
target/release/oracle --restore work/backup-001 --to work/recovered
target/release/oracle --ha work/recovered --member 0
```

The source can stay online. Snapshot acquisition waits up to 15 seconds for
the publication lock and holds a shared lock while reading the committed
image. Commits may wait during that read. Uncommitted writes are excluded.
Destination I/O happens after releasing the source lock. Allow memory for
the snapshot and serialization. The command prints the source generation.
The new directory starts its own history at generation 1. No existing target
is replaced. Restore into a new path and verify your data before switching
clients. The command uses the current binary's HA storage format. It provides
a full snapshot, without point-in-time log replay, encryption or retention
management. Protect the backup as you would the live database.

## NUMA placement

Use `--numa auto|off|interleave|node:N` or set `ORACLE_NUMA` for the server, local SQL or either benchmark. The CLI flag takes precedence. The effective choice is printed at startup.

- `auto` keeps inherited placement on single-node Linux and when a non-default policy is already set. Otherwise it interleaves future allocations over allowed memory nodes. Discovery or policy failure falls back with a diagnostic.
- `off` leaves placement alone. Use this for external placement tools.
- `interleave` requires kernel interleaving across allowed memory nodes.
- `node:1` binds future allocations to node 1 and restricts execution to that node's already-allowed CPUs. Unavailable nodes or failed explicit policies abort startup.

Size RAM for the entire database, query intermediates and snapshots. The engine has no spill path, admission control or page locking. The OS can still swap. Placement applies to new pages on the calling thread and its future workers. It does not migrate existing allocations. SQL parallelism is opt-in through the Rust batch API described below.

## Resident SQL execution

Scans bind column positions once per operator. Simple predicates compare borrowed cells. Projections copy just their outputs and ordinary COUNT, SUM, AVG, MIN and MAX can accumulate directly from the scan. Large numeric IN lists use a hash table. Eligible USING joins carry only referenced columns and can reject rows before the next inner join. Queries requiring complete inputs, including windows and grouping sets, keep their materializing paths.

For eligible numeric equality predicates on tables with at least 64 rows, each store or HA session builds up to eight temporary hash indexes on demand. The first probe pays for the build. Each index stores row positions and checks table identity before reuse. Appends extend existing indexes, changes to indexed keys invalidate them, and updates to other columns preserve them. Indexes are rebuilt as needed after restart. Budget additional RAM per client for these indexes, especially on high-cardinality columns. CREATE INDEX still represents metadata in this SQL subset.

## Embedding and verification

Call `oracle_rust::numa::configure("auto")?` before building a `Store::memory()` and pass it to `sql::run_sql_with`. For explicit transactions use `Store::begin`, `commit` and `rollback`. Snapshots share tables and copy a touched table on its first write. `sql::run_sql` uses a thread-local memory session. `Store::new(path)` plus `load()` retains the file-backed API. Call `root()` for the store path. `save()` requires no active standalone transaction. The public table vector now contains Arc handles. Use `Db::table_mut` for copy-on-write access.

```sh
cargo test --release
# On Linux where these policies are allowed, select an available node.
TEST_NUMA_NODE=0 cargo test --release --test resident -- --ignored
ORACLE_NUMA=auto ./target/release/tpch
ORACLE_NUMA=auto ./target/release/tpcc
```

These adapted, single-threaded teaching workloads write reports under `work/tpch` and `work/tpcc`. They do not read or delete earlier benchmark databases. See `oracle-rust-handoff.md` for project history and limitations.

## Docker NUMA test

Give each independent database exactly one memory node and CPUs from that same node. The test runs from the project root on x86-64 Linux with glibc, static BusyBox at `/bin/busybox`, Docker and a local image without declared volumes. It uses the release binary, host loader and linked libraries from a read-only mount. No image pull or new host service is required.

```sh
cargo build --release --bin oracle
# Example topology with CPU 0 on node 0 and CPU 1 on node 1
IMAGE=busybox:local sh tests/docker-numa.sh 0:0 1:1
# Single-node example with logical CPUs 1 and 65
IMAGE=busybox:local sh tests/docker-numa.sh 0:1,65
```

Substitute your existing local image and canonical CPU lists from sysfs. Each argument is `node:cpu-list`. The test uses `--cpuset-mems` and `--cpuset-cpus` with `--numa auto` and checks kernel masks, a 1 MiB SQL value, local heap pages and rejection of other nodes. It holds sessions open until all containers are ready. Each database is private to its process. Docker's default seccomp can block explicit memory policies, so a single-node cgroup needs no extra capability. Test logs are under `work/resident/docker-numa.*`.

### Single-node Docker crash recovery

Run one durable member without a standby on a single NUMA node. Use an existing local image and CPUs local to that node.

```sh
IMAGE=busybox:local sh tests/docker-ha.sh 0:1,65
```

The test confirms that the writer sees an uncommitted update, delete and insert while a second session sees the committed balances. It sends SIGKILL to the sole database process, requires exit 137 and restarts the same container from the host directory. It checks the exact committed rows, commits another insert and repeats the crash and cold restart. The volatile `--memory` mode cannot recover after a process exit.

### Docker failover test

Run on a Linux Docker host with two distinct memory nodes. Substitute two valid node and CPU pairs. The test creates a fresh cluster under `work/resident` and starts exactly two disposable containers with one local node each.

```sh
IMAGE=busybox:local sh tests/docker-ha.sh 0:0 1:1
```

The script verifies the live kernel masks, standby generation, SQL results and exit status 137 after each targeted SIGKILL. It holds an uncommitted insert open during the first kill, verifies primary-key enforcement and rollback after promotion, restarts the former writer as a standby, kills the new writer, then tests recovery with both members down. Only the containers created by that run are removed. Keep the cluster directory for inspection. The script assumes a local Docker daemon and access to its host process IDs.


### Publication failure test

On Linux with strace fault injection available, run the following from
the project root. It traces only disposable test writers.

```sh
cargo test --release --locked --test failover publication::publication_boundaries -- --exact --ignored --nocapture
```

The test injects one I/O error per run and waits for a warm standby to
promote. A failure syncing either replica directory, writing or syncing
the temporary manifest, or renaming it must leave the prior generation
visible. If the root sync fails after rename, the new generation can
already be visible despite the lost reply. The test checks two updates
and one append after promotion and again after a new commit and cold
restart. A delayed syscall trace checks
that both directory syncs overlap, finish before the staged write and
run again if an inactive slot is missing from one replica. This test
uses the mounted filesystem. A power cut can have a different outcome.

### Standalone guest power loss test

Run `bash tests/power-loss.sh standalone` after building the release
binary. The test boots a disposable ext4 guest and cuts power with an
open standalone transaction, abandoned staging, and an acknowledged
commit. The injected syscall cases are in
`cargo test --release --test failover local:: -- --include-ignored`.
They require strace.

### Guest power loss test

On x86-64 Linux, use a local release build, static BusyBox at
`/bin/busybox`, glibc, QEMU with TCG, cpio and mkfs.ext4. Set `KERNEL`
to a readable x86-64 Linux kernel with initramfs, serial console,
devtmpfs, virtio PCI and block, ext4 and named proc wait channels
built in. The test uses `wait_for_partner` to identify a blocked FIFO
open. It was exercised with Ubuntu 7.0.0-56-generic.

```sh
cargo build --release --locked --bin oracle
KERNEL=work/resident/kernel bash tests/power-loss.sh
```

The script creates a private 128 MiB raw disk, then boots a 512 MiB guest
six times without a network or host mounts. It kills QEMU during a live
uncommitted write, before manifest publication and after a commit reply.
It repeats the latter two cuts with previously synchronized slot names.
After each restart it checks the generation, both balances and every
ledger ID. The ledger uses a large base and both suffix slots.
The last kill disposes of the verification guest. Inspect the
disk and serial logs under `work/resident/power.*`. The test discards
guest RAM and exercises ext4 recovery. Host storage remains powered,
so the test cannot verify physical drive power-loss behavior.

## Parallel SQL batches

For a closed list of SQL strings, parse them with
`oracle_rust::sql::batch::parse_batch(&sql, workers)`. Then call
`oracle_rust::sql::batch::Batch::prepare(&mut store, &statements, workers)`
and then `execute()`. Use 1 to 64 workers on a resident store. The plan
splits table-local reads, inserts and updates across scoped workers and
returns replies in statement order. A failed worker rolls back the whole
batch. An existing transaction can still roll back a successful batch.
The compiler rejects joins, session-dependent expressions, foreign keys,
CHECK constraints, defaults and other unproven dependencies before launch. The ordinary SQL entry points
support the broader syntax.

Numeric equality probes check the current rows before choosing a layout.
Consecutive integer IDs use direct offsets. Repeated IDs in a compact
range share one array of matching positions in table order. Sparse and
fractional numeric keys use hash buckets. Unsupported mixtures use a
scan. Index building remains part of execution, and each candidate still
passes the generated SQL predicate.

When no uniqueness comparison, CHECK or foreign key needs a complete
candidate, UPDATE stages only assigned cells. Expressions read the original
row and all matches validate before any replacement. The batch keeps
displaced cells and rows until success so it can undo repeated writes.
Snapshots still require a private copy of a shared table on its first write.

For [prepared execution measurements](oracle-rust-benchmarks.md#fully-prepared-execution-2026-12-27),
use `Batch::prepare_executable(&mut store, &statements, workers)?`. It
rejects any site requiring generic dispatch and compiles native paths
before returning. Create a `sql::batch::ReplyBuffers::default()` once
per caller. Start the execution clock immediately before calling
`plan.execute_into(&mut buffers)?`. This single-use plan owns its literal inputs and
borrows the store exclusively. It does not run a warm-up transaction.
Row access, index construction, constraints, undo and SQL replies remain
part of execution. Strict preparation accepts signed numeric literals
in INSERT VALUES, including decimal exponents. An expression such as
`-(3+2)` still requires the broader batch entry point used by HA.

`execute_into` returns a vector of borrowed UTF-8 replies in SQL order.
Each worker appends to a private buffer and records each visible range.
For direct filtered queries without ordering, the generated scan writes
each hit immediately. It writes the maximum row count on the first hit
and patches only the digits if fewer rows qualify. Ordered queries keep
positions for sorting and FETCH. Typed callers still own their rows.
The next call resets the lengths, leaving the allocations available for
reuse. Finish reading the slices before borrowing the buffers again.
Drop the pool to release retained capacity. Use `execute()` when the
replies must outlive the pool. That API copies each reply to an owned
String. The general batch path can also create temporary strings for
statements that require runtime binding.

A simple ordered query can sort on input columns that it omits from
the result. The strict prepared path accepts eligible single-table
column projections with or without a filter, including a first-row
lookup such as

```sql
SELECT o_entry_d, o_carrier_id
FROM orders
WHERE o_c_id = 92 AND o_d_id = 2 AND o_w_id = 1
ORDER BY o_id DESC FETCH FIRST 1 ROWS ONLY
```

The native loop reads the sort key from the source row. It never
adds that field to the reply buffer. Output aliases take precedence
over unqualified input names, and ordinals count only output columns.
Qualify a sort key to disambiguate it. DISTINCT and compound results
cannot add new source columns for sorting. The general pipeline
supports offsets and tied rows. Arbitrary unselected sort expressions
remain outside this support.

The HA server reuses buffers within each connection, sends the slices
with vectored writes and releases the pool if it would retain more than
1 MiB between requests. This idle memory bound is separate from the
configured payload limit. A new CLI invocation opens a new connection.

A complete batch body already in the socket reader is parsed directly
from that buffer. Fragmented input uses separate reusable storage with
a 1 MiB idle cap. The CLI sends header and body together using vectored
I/O. These changes avoid extra application copies. See the
[transport measurements and kernel paths](oracle-rust-benchmarks.md#local-batch-transport-and-nic-receive-assessment-2026-12-27)
for the limits of Unix sockets and the tested NIC.

Integer keys and projected cells with magnitude at least 2^53 retain
their signed 64-bit values in the typed native path. These integers
print as digits without a decimal suffix. The SQL engine still uses
binary64 for decimal literals, mixed floating arithmetic and results
outside signed 64-bit storage. It does not implement arbitrary-precision
Oracle NUMBER arithmetic. Review any updates made with affected keys
on older builds against their source. The fix for
[I14](oracle-rust-issues.md#i14--adjacent-large-integers-compare-equal-in-sql-m39ab)
does not reconstruct past writes.

To use the same execution path on a running HA primary, pass all statements
to a single client invocation. Create the tables first using the regular
client. This example uses two independent tables in a fresh HA database.

```sh
target/release/oracle --connect work/cluster <<'SQL'
CREATE TABLE balances (id NUMBER PRIMARY KEY, balance NUMBER)
INSERT INTO balances VALUES(1,100)
CREATE TABLE audit_events (id NUMBER PRIMARY KEY, amount NUMBER)
SQL
target/release/oracle --connect work/cluster --batch-workers 2 <<'SQL'
UPDATE balances SET balance=balance+10 WHERE id=1
INSERT INTO audit_events VALUES(1,10)
SELECT balance FROM balances WHERE id=1
SQL
```

The batch client reads stdin through EOF, with one complete statement per
line. Each request can contain up to 16,384 nonempty statements and 16 MiB.
DDL and explicit transaction commands are outside the batch subset. SQL
errors return a nonzero exit status. A successful write batch publishes one
durable generation. A read-only batch uses the current snapshot. A dropped
connection after publication can leave the client uncertain about the
outcome. Check business keys before retrying. Assign no more workers than
available CPUs and budget memory for private copies of modified HA tables.

For the opt-in durable warehouse test, run `bash tests/benchmark/tpcc/check.sh`
and pass its trace directory to `bash tests/benchmark/tpcc/commits.sh DIR`.
This creates disposable local processes, kills them and verifies recovery
with 1, 2 and 4 clients. Every autocommit request in these traces must
complete without a serialization retry. Explicit transaction conflicts
are checked separately. See [durable measurements](oracle-rust-benchmarks.md#autocommit-writer-admission-2026-12-27).

To verify [shared reply traffic on the warehouse trace](oracle-rust-benchmarks.md#warehouse-reply-bytes-after-recovery),
use the same trace directory from `check.sh` and run the following
from the project root on Linux with `strace` installed.

```sh
bash tests/benchmark/tpcc/durable.sh DIR --check-shared
```

This starts disposable local processes with 8 MiB slots, checks the
mapped write batch, kills the primary and compares both transports
against the nine recovered tables. The client traces and output stay
under `DIR/ha.*`. Without the flag the original socket test runs and
requires no tracer. Keep traced runs separate from throughput tests.
