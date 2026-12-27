# Oracle Rust Clone

Single-user Rust SQL and PL/SQL engine with a resident database and optional JSON persistence. Build and run a local SQL session from the project root.

```sh
cargo build --release
./target/release/oracle --sql <<'SQL'
CREATE TABLE items (id NUMBER PRIMARY KEY, label VARCHAR2(20))
INSERT INTO items VALUES (1, 'alpha'), (2, 'beta')
SELECT * FROM items ORDER BY id
SQL
```

Each line is a complete statement. EOF closes the session. **The default database is volatile.** Restarting loses all changes, including committed rows. Use `-d work/dbms-data` to reopen the previous default directory or `-d DIR` for another persistent database. SQL still autocommits each DML statement. SAVEPOINT and ROLLBACK TO use typed snapshots. Explicit COMMIT or ROLLBACK clears savepoints. The TNS listener remains the default without `--sql`. It answers CONNECT only. SQL*Plus interoperability remains open.

## NUMA placement

Use `--numa auto|off|interleave|node:N` or set `ORACLE_NUMA` for the server, local SQL or either benchmark. The CLI flag takes precedence. The effective choice is printed at startup.

- `auto` keeps inherited placement on single-node Linux and when a non-default policy is already set. Otherwise it interleaves future allocations over allowed memory nodes. Discovery or policy failure falls back with a diagnostic.
- `off` leaves placement alone. Use this for external placement tools.
- `interleave` requires kernel interleaving across allowed memory nodes.
- `node:1` binds future allocations to node 1 and restricts execution to that node's already-allowed CPUs. Unavailable nodes or failed explicit policies abort startup.

Size RAM for the entire database, query intermediates and snapshots. The engine has no spill path, admission control or page locking. The OS can still swap. Placement applies to new pages on the calling thread and its future workers. It does not migrate existing allocations or parallelize SQL.

## Embedding and verification

Call `oracle_rust::numa::configure("auto")?` before building a `Store::memory()` and pass it to `sql::run_sql_with`. For explicit transactions use `Store::begin`, `commit` and `rollback`. Snapshots share tables and copy a touched table on its first write. `sql::run_sql` uses a thread-local memory session. `Store::new(path)` plus `load()` retains the file-backed API. The public table vector now contains Arc handles. Use `Db::table_mut` for copy-on-write access.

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
