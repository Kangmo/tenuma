# oracle-rust-issues.md — Unresolved known issues

Format per `AGENTS.md` rule 10 and the parent template: every entry gives
(1) reproduce, (2) root cause, (3) solution, (4) resolved, and the
milestone it came from. Status as of 2026-12-27 (HEAD `bc6a05a`).
Experience-log background is in `oracle-rust-exp.md`; mental-trace findings
in `oracle-rust-review.md`.

## Resident service update, 2026-12-27

I3 and the reload portion of I5 concern the legacy JSON path. The HA service persists typed table constraints and verifies the catalog and table checksums. M25 added temporary hash probes to eligible joins. CREATE INDEX remains metadata only. The new multi-session SQL path uses a local Unix socket.

The 2026-12-28 language compatibility scope withdraws issue I1.

## Open issues

### I1 — Real `sqlplus` cannot connect: `ORA-12561` (`nsevSetNT`) — WITHDRAWN (goal change 2026-12-28)

- **Milestone:** M9 (`ce1a556`).
- **Reproduce:** start `./target/release/oracle -l 1521`, then connect with
  the reference `sqlplus` from the free 23ai RPM. The client fails with
  `ORA-12561: TNS:unable to find listener`.
- **Root cause:** both packet checksums (`nsck16`, header `[6:8]` and
  whole-packet `[2:4]`) and the ACCEPT response body (`nsgetaddr` shape,
  type 9) were solved and now pass — sqlplus moves past `ORA-12569`
  (checksum) and `ORA-12592` (bad packet). The remaining failure is inside
  the client's receive path: `nsfull_pkt_rcv` calls `nsevSetNT`, which
  fails on null client event-state fields (`field_8` / `*(field_8+0x318)` /
  `field_80`). The receive layer never parses the response body, so the
  failure is client-side event state set during CONNECT processing, not
  a packet byte the server controls. Evidence: `oracle-rust-exp.md`
  "M9 ACCEPT — checksum + response-body findings".
- **Solution:** none required. Goal changed 2026-12-28: compatibility is
  sustained at the SQL and PL/SQL language level; `sqlplus`/JDBC/ODBC
  wire interop is out of scope. The M9 checksum/ACCEPT work remains as
  local-transport evidence only.
- **Resolved:** withdrawn (closed by goal change, not by fix).

### I2 — `extract_sql` heuristic can truncate SQL

- **Milestone:** M1.
- **Reproduce:** send a multi-statement or unusually laid-out packet
  through the raw client; the SQL text is cut at the first separator
  found after the first SQL keyword.
- **Root cause:** `extract_sql` in `src/net.rs` scans for the first SQL
  keyword and cuts at a separator instead of parsing the packet body.
- **Solution:** parse the query packet body properly (length-prefixed
  fields) instead of keyword scanning.
- **Resolved:** no (documented workaround: verified for single-statement
  `SELECT 1 AS x FROM DUAL` and simple DDL/DML).

### I3 — `store::parse_db` hand-written scanner is not fuzz-tested

- **Milestone:** M3.
- **Reproduce:** round-trip a database containing nested/escaping
  content (quotes, newlines, delimiters inside text values) through
  `db.json` encode/decode; edge cases may corrupt or drop fields.
- **Root cause:** hand-written scanner with no serde and no fuzz
  coverage; only the basic round-trip test exists.
- **Solution:** add property/fuzz round-trip tests over adversarial
  values, then fix the scanner or replace it with an explicit escaping
  scheme.
- **Resolved:** no.

### I4 — DATE/TIMESTAMP stored as ISO text, not a date value type

- **Milestone:** M10 / M17f.
- **Reproduce:** `SELECT DATE '2026-02-30' FROM DUAL` is rejected by
  format validation (ORA-01847, M17f), but date arithmetic and
  comparisons are lexicographic text operations; `SYSDATE`/`CURRENT_DATE`
  return text timestamps.
- **Root cause:** `Value` has no date/time variant; literals are stored
  as ISO `Text` and compared lexicographically.
- **Solution:** add a real date/timestamp value type with arithmetic and
  proper `TO_DATE`/`TO_CHAR` format handling. Next milestone M19.
- **Resolved:** no.

### I5 — Indexes are metadata only; table-level constraints not persisted

- **Milestone:** M11f/M11g.
- **Reproduce:** `CREATE INDEX` succeeds but lookups still scan every
  row (visible in TPC-H Q5, ≈1.9 s nested-loop join). Restart the
  server: table-level constraints declared at `CREATE TABLE` are not
  re-enforced after reload.
- **Root cause:** index definitions are recorded but no B-tree/hash
  structure is built; table-level constraint definitions are parsed
  and enforced in-session but not written to `db.json`.
- **Solution:** build a usable index structure (B-tree or hash) and
  persist table-level constraints in `db.json`. Next milestone M20.
- **Resolved:** no.

### I6 — Window frame clauses parsed and ignored; fragile ORDER BY expressions

- **Milestone:** M11c.
- **Reproduce:** `ROWS BETWEEN 1 PRECEDING AND 1 FOLLOWING` over a
  window function returns whole-partition results instead of framed
  results. `ORDER BY` on an arbitrary expression resolves through a
  fragile default-column-name path.
- **Root cause:** frame clauses are parsed into the AST but never
  evaluated in `src/mlir.rs`; ORDER BY expression resolution relies
  on `default_col_name`.
- **Solution:** evaluate frame bounds during window aggregation and
  resolve ORDER BY expressions directly.
- **Resolved:** no.

### I7 — PL/SQL deferred features

- **Milestone:** M12 (interpreter), M15/M16 (codegen).
- **Reproduce:** packages, `%TYPE`/`%ROWTYPE`, records, collections
  (`TYPE ... TABLE`, `VARRAY`), parameterized cursors, `FOR ... IN`
  cursor loops, `BULK COLLECT`, dynamic SQL (`EXECUTE IMMEDIATE`),
  `GOTO`/labels, `PRAGMA`, `RAISE_APPLICATION_ERROR`/`SQLCODE`/
  `SQLERRM`, and persistent (schema-level) routines all fail or are
  absent; routines are session-scoped only.
- **Root cause:** M12 scoped to the interpreter subset listed in
  `oracle-rust-plsql-gaps.md`; not yet implemented.
- **Solution:** implement in dependency order: records/collections →
  parameterized cursors → dynamic SQL → packages + persistent storage.
  Next milestone M21.
- **Resolved:** no.

### I8 — Unknown scalar function silently evaluates to NULL

- **Milestone:** M11a (statement-level traps fixed; function default remains).
- **Reproduce:** `SELECT NOSUCHFN(1) FROM DUAL` returns NULL instead
  of `ORA-00904: invalid identifier`.
- **Root cause:** the default arm of `eval_call` in `src/sql/mod.rs`
  returns `Value::Null` for unrecognized function names.
- **Solution:** return an `ORA-00904`-style error for unknown function
  names (parse or evaluation time). Many formerly missing functions
  were verified present on 2026-12-27 (DECODE, NULLIF, NVL2, FLOOR,
  CEIL, LPAD/RPAD, INSTR, REPLACE, GREATEST/LEAST, CHR, TO_CHAR,
  TO_DATE, TO_NUMBER, POWER, SQRT, ASCII, INITCAP, REGEXP_*); still
  unimplemented: `SYS_CONTEXT`, `DBMS_*` packages other than
  `DBMS_OUTPUT`, timezone-aware `SYSDATE`.
- **Resolved:** no.

### I9 — Compiled PL/SQL cosmetic divergences

- **Milestone:** M15/M16.
- **Reproduce:** a numeric block compiled to x86-64 prints integral
  FLOAT values without decimals (`55` instead of `55.000000000000000`);
  boolean-typed assignments/`PUT_LINE` arguments are never compiled
  and fall back to the interpreter.
- **Root cause:** `plsql_codegen` formats integral f64 values as
  integers; the MIR eligibility check rejects boolean value positions
  (a stored 1.0/0.0 would print as a number).
- **Solution:** match `Value::Float` text formatting in the codegen
  PUT_LINE path; accept boolean values in the MIR frame.
- **Resolved:** no (cosmetic; results are otherwise identical).

### I10 — Resource budgets within a session

- Milestone M40c, open.
- Reproduce by inspecting the request path from HA handle through Session::batch.
  A valid statement can return many rows and the service materializes the reply
  before sending its length. Socket inactivity settings apply to reads and writes.
- Root cause. Neither the request byte limit nor a worker reservation bounds
  intermediate data, response size, retained snapshots or execution time.
- Proposed solution. Account for allocations and elapsed execution across the
  entire transaction, implement cancellation at safe points and verify rollback
  and continued service under pressure.
- M40d1 partially resolved. ORACLE_MAX_REPLY_BYTES bounds successful
  payloads before publication and across all batch workers. A 65-byte
  SELECT or RETURNING under a 64-byte limit now fails. The explicit
  transaction is discarded. A reply exactly at the limit is accepted.
- Resolved no. Intermediate results, parallel in-progress buffers,
  retained snapshots and execution time remain outside this budget.
  Limit the service to trusted clients and provision for peak RAM.

## Resolved issues (kept for history)

| Issue | Milestone | Fix |
|-------|-----------|-----|
| Hardcoded auth (`DEFAULT_USERS` only) | M2 | Credential table `ORACLE_USERS` + `users_from` |
| Parser SQL surface gaps (GROUP BY, IN, LIKE, JOIN, UNION, …) | M10 | Parser/executor rewrite, `1637047` |
| Silent-NULL / `Statement::Empty` traps | M11a | Errors raised instead of silent defaults, `7097374` |
| M9 greeting checksum (ORA-12569) | M9 | Client-first framing + `nsck16` dual checksums, `ce1a556` (I1 later withdrawn by goal change 2026-12-28) |
| SQL gaps verified missing (INSERT ALL/FIRST, CONNECT BY, PIVOT, SYNONYM, …) | M17a–f | Implemented and tested, 56/56 green |
| Doc filename placeholders (`ooo-*`, then literal `subject-*`) | — | Renamed to `oracle-rust-*`, rule 10 pinned, `bc6a05a` |

## I11 — ORDER BY of a source column absent from the projection (M39n)
- Reproduce on t(id number, priority number) with SELECT id FROM t ORDER BY priority.
- Cause. resolve_order only searches the projected column labels and reports ORA-00904.
- Proposed solution. Bind eligible source expressions to hidden order slots and strip them at the output boundary while preserving DISTINCT and grouping rules.
- Resolved no. Logged while preparing the independent ordered filter probe. Existing benchmark SQL projects the order keys.

## I12 — Materialized numeric result formatting cost (M39x)
- Reproduce with the uninstrumented rows mode in tests/benchmark/tpcc/costs.sh at 1,024 rows on CPU 2. Alternate 15 pairs with da447e6. See the embedded result writers section of oracle-rust-benchmarks.md.
- Cause under investigation. Byte checks are gone but objdump shows a separate result test after calling write_field for each String field. The original c5415f8 caller handled formatting failure inside the callee. The timing contribution of this difference has not been isolated.
- Proposed solution. Measure the String specialization and direct number conversion independently. Keep byte checks on the HA path and compare exact output across numeric boundaries.
- Resolved yes in M39z. A test writer isolated 218 general formatting calls in the integer fixture. The itoa stack buffer removed all 218, and 1,024-row materialized formatting now beats the pre-budget baseline by 65.67% in paired elapsed time. The individual contribution of the earlier error branch was not isolated.

## I13 — Strict preparation of signed INSERT literals (M39y)
- Reproduce with Batch::prepare_executable on INSERT INTO jobs VALUES(1,64,-2,NULL) after creating four numeric columns. It returns ORA-02070. Ordinary SQL accepts the same row.
- Cause. The parser represents the sign as a unary operation. Insert::bind requires every value to be Expr::Lit.
- Proposed solution. Support signed numeric constants with the same checked semantics as the native scalar path, preserving zero sign and boundary behavior. Keep side effects out of preparation.
- Resolved yes in M39ab. VALUES recognizes a single sign on a numeric literal. Verified strict preparation without execution, exact storage, rollback and compound-expression rejection.

## I14 — Adjacent large integers compare equal in SQL (M39ab)
- Reproduce with CREATE TABLE wide(id number primary key, n number) and INSERT INTO wide VALUES(1,9007199254740992),(2,9007199254740993). SELECT id FROM wide WHERE n=9007199254740993 and UPDATE wide SET n=11 WHERE n=9007199254740993 both hit two rows. A negative pair has the same issue. INSERT RETURNING, SELECT and ORDER BY can lose the distinction too.
- Cause. The stored signed integers are exact. Both the numeric machine-code frame and direct projection convert them to binary64. A hash candidate collision can therefore survive the residual filter. Mixed typed comparisons also promote integers. The packed count and ordered early exit rely on those conversions.
- Proposed solution. Route unsafe input conversions through the precompiled typed ABI. Check literals, rebound parameters and row cells. Keep typed comparisons and projections exact. Require a lossless proof before using packed and order shortcuts. Keep candidate keys distinct from comparison semantics.
- Resolved yes in M39ab1 for stored integers, literal inputs and mixed comparisons. Distinguish wide templates, use typed native exits, preserve integers through output and compare rounded ties in i128. The eight regression tests, 18,468 live comparison results around two process kills and the Docker recovery probes passed. The change does not repair historical updates or provide arbitrary-precision decimal arithmetic.

## I15 — Ordered first-row timing after wide integer checks (M39ab1)
- Reproduce with 15 alternating pairs of the unmetered costs.sh rows runner at size 1,024 on CPU 2 compared with 401cbff. The prepared_first fixture scans an unordered input with ORDER BY id DESC FETCH FIRST 1. It was slower in all 15 pairs, with a 6.15% median elapsed increase.
- Cause under investigation. Wide integer admission adds a test to the numeric frame and projection, including repeated order comparisons. The contribution of each has not been isolated. Do not infer the cause from a timed sample alone.
- Proposed solution. Count visits, conversions and copies in the buffer and cache rounds. Measure a typed ordering specialization with wide, mixed and NULL controls. Preserve exact integer comparison, ties and the complete output.
- Resolved no. Track together with M39ab2 and M39ab3.

## I16 — Cold projection and full-table update timing (M39ab2a)
- Reproduce by alternating 15 unmetered costs.sh rows runs against 728d127 on CPU 2 or 44. At size 1,024 compare prepared_project, prepared_reuse and prepared_update with identical output checks. Three sets showed cold projection 1.04–3.46% slower and full-table update 4.11–4.77% slower.
- Cause partially identified. The pooled cold projection grows a contiguous allocation and requests 1,542,963 cumulative bytes versus 805,169 previously. Warm execution requests 17,329. The update does not show comparable growth. Isolate the extra projection sample before UPDATE, code layout, row copies and replacement staging before attributing its timing.
- Proposed solution. Measure fused projection, first-use reservation and warmed selection scratch separately. Compare an isolated update with the same preceding work and inspect the generated mutation calls. Preserve exact values and undo semantics.
- Resolved no. Track with M39ab2b and M39ab3.

### M39ab2b.1 retest of I15 and I16, 2026-12-27

- I15 remains open. Repeat the 15 pairs on CPUs 2 and 44 against
  401cbff. First-row time was 5.73% and 2.93% higher. Ordering still
  uses the original position list and exact comparison.
- I16 remains open for projection. Compared with 728d127, cold projection
  was 7.14% and 7.53% slower and UPDATE was 0.33% and 0.86% faster.
  Against 8eb7775 warm projection was 2.90% and 4.70% slower. Fusing
  saves scratch but interleaves predicate and formatter work. Isolate
  that effect from the callback and output writer in M39ab3. UPDATE
  recovered on both masks without changing its algorithm. The cause
  of the earlier UPDATE regression is unproven.

### M39ab3a retest of I16

Repeat the 1,024-row prepared update against the b1c292d cost binary
with 30 balanced pairs on CPU 2 and CPU 44. It took 1.68% and 1.46%
longer. Both direct projections improved. The update scans the entire
table without an equality probe. Isolate validation and binding cleanup
from code placement before attributing the change. Resolved no.

## I17 — Materialized numeric formatting time (M39ab3a)

- Reproduce by alternating the unmetered costs.sh rows binaries from
  b1c292d and M39ab3a, 30 pairs each on CPU 2 and CPU 44. Compare the
  format phase at size 1,024. Time increased 20.41% and 21.15%.
- Root cause open. This phase calls format_result on existing rows.
  Neither changed index code nor group transitions run in this phase.
  The two binaries have matching instruction mnemonics and lengths for
  format_bounded and write_field<String> at different addresses.
- Proposed solution. Isolate the unlimited writer and numeric conversion,
  control instruction placement, and check allocation counts alongside
  both the standalone formatter and actual prepared execution.
- Resolved no.

### M39ac2a retest of I15, I16 and I17

- Reproduce with 30 alternating pairs of the 20c2ace and M39ac2a
  unmetered rows runners at 1,024 rows. On CPUs 2 and 44 respectively
  cold projection rose 13.04% and 13.27%, warm projection rose 12.01%
  and 10.90%, first-row time rose 2.27% and 2.58% and update time rose
  1.99% and 1.71%. Standalone formatting improved 14.42% and 18.01%.
- Cause under investigation. Both projections used two munmap calls
  and identical fresh allocation and byte counts on both builds.
  The width-two stream site retained its length. Disassembly shows
  additional frame dispatch, slice bounds and a change from register
  arguments to two stack arguments on the numeric predicate path.
  The earlier standalone format regression is against a different build.
- Proposed solution. Compare the same binaries with isolated changes to
  numeric dispatch and binding while preserving the frame length check.
  Include ordered, NULL, wide integer, fractional and missing inputs.
  Resolved no.

### M39ac2b controlled retest

The additional full-scan regression introduced in 246af59 is resolved.
Repeat 30 alternating pairs at 1,024 rows on each of CPUs 2 and 44.
The numeric path had added a non-inlined helper with stack arguments
in every predicate. Inlining the checked implementation restored both
cold and warm projection beyond 20c2ace on both CPUs. Ordered reads and
updates also improved. Grouping metadata alone was insufficient.
The older I15, I16 and I17 baselines differ. Standalone formatting was
0.58% and 7.24% slower than 246af59 but 13.85% and 13.65% faster than
20c2ace. Keep these historical issues open for controlled comparison
with the original baselines.

### Historical controls after M39ac2b

Repeat the [original row controls](oracle-rust-benchmarks.md#original-row-controls)
using the exact original caller API, thirty rounds per CPU. Rebuild the
unchanged 728d127 runner with the current release library to test owned
strings and use the current unmetered cost runner for borrowed output.

- I15 resolved for the original ordered first-row fixture. The checked
  numeric call now runs inline. Against 401cbff the owned result took
  7.28% and 7.58% less time, winning all 60 pairs.
- I16 projection recovered. Against 728d127, owned cold projection
  took 10.44% and 11.13% less time. Borrowed projection also improved
  against b1c292d. The owned update still took 7.68% and 7.74% longer
  against 728d127 in spite of faster borrowed updates versus 20c2ace.
  Resolved no for the update. Compare both entry points in one binary
  and isolate reply ownership, staging and code placement.
- I17 remains open. Standalone format took 4.72% and 3.97% longer than
  b1c292d, losing 23 of 30 pairs on each CPU. The input was materialized
  before the timer. Isolate writer placement and conversion separately.

### I18 — Sorting by an unprojected source column, found in M40j

- Reproduce on 2198133 or the new build with a table t(id int, v int).
  Run `select v from t where id>1 order by id`. It returns ORA-00904.
- Cause. mlir::resolve_order only searches output column names.
- Proposed fix. Bind unambiguous source keys in eligible simple SELECT
  statements, retain them for sorting and omit them from the reply.
  Cover aliases, positions, DESC, NULL ordering and DISTINCT restrictions.
- Resolved no. The storage tests select both columns and assert all values.

### I19 — Large mapped reply timing, observed in M40j

- Reproduce with the direct client, CPU 2 server and CPU 44 client,
  1,536,277-byte UTF-8 reply, CRC32 consumption and a 2 MiB slot.
- Cause unresolved. The producer copy and ACK remain. The previous
  binary showed the same variation. Reversing the connection order
  did not yield a win on CPU 44 in any of 30 pairs per build.
- Use a smaller slot to select the stream above its capacity. Profile
  the producer copy, page activity and client consumption separately.
- Resolved no. A universal threshold is unproven.

### I20 — Local SQL shell accepts a bare BEGIN as an empty PL/SQL block

- Milestone M39ac2c. In the standalone --sql session, create a table,
  send BEGIN on its own line, insert, roll back and select. The insert
  survives. The HA socket correctly restores the prior state.
- The local parser sends every BEGIN to PL/SQL. Only the HA session
  recognizes explicit transaction start commands before parsing.
- Share exact transaction command matching and use Store::begin in
  the standalone shell. Preserve real PL/SQL blocks. Verify rollback,
  nested starts, savepoints, commit and close.
- Resolved yes. Standalone and HA recognize complete starts using
  lexed tokens. Four regression tests passed. The forced-exit check
  reopened only the committed row. The earlier binary reopened both.

### I21 — Isolate prepared row timing differences observed in M39ac2d

- Reproduce with the unmetered costs.sh rows binary, 1,024 rows,
  16 statements, CPUs 2 and 44. Rotate all six execution orders of
  ae166a2, 10d1975 and M39ac2d five times. Check prepared_reuse,
  prepared_project and prepared_groups.
- Root cause open. The full-scan drop first appears in 10d1975.
  There is no equality probe. The two-column native leaf has the
  same 376 instructions after normalizing addresses across all three
  builds. Four-match counts include index construction and are
  2–6% slower in M39ac2d than in 10d1975 in this sweep.
- Next isolate layout sensitivity, cold build cost and warm probes
  using repeated in-process controls and full mixed-trace validation.
- Resolved no. The positive mixed result does not settle either case.

### I19 follow-up — M39ab5c

- Repeated the 1,536,277-byte query with both connection orders and
  CPUs 3/44. On the old server the second connection incurred 630–715
  minor faults per request for either transport. The new direct text
  path avoids the owned result set. Median faults fell to zero and the
  mapping won 96/96 large pairs. See the paired benchmark tables.
- Resolved for the measured reproducer. The cause of the allocation
  sensitivity and a general transport threshold remain open.

### I21 follow-up — M39ab5c

- Twenty alternating pairs against e785bf1 on CPUs 2/44 gave +31.82%
  and +31.80% for prepared_reuse and +0.08% and −0.74% for grouped
  counts. Standalone text now uses the batch writer. The prepared
  algorithm did not change. Keep binary layout sensitivity open.

### I22 — Qualified MERGE assignment rejected in M39ac2e controls

- Reproduce with dest(k,v) and inputrows(k,v). Run
  `merge into dest d using inputrows s on (d.k=s.k) when matched then update set d.v=s.v`.
  The old release reports ORA-00911. Replacing d.v with v succeeds.
- Parser::parse_merge reads a single identifier for the target and
  then expects the assignment operator. The qualifier dot remains.
- Bind a target-qualified assignment after validating the qualifier,
  preserve plain assignments and reject unexpected owners.
- Resolved no. The constraint change does not change parsing.
- Resolved yes in I22. Match the qualifier against the target alias or
  table. Bind both target lists before visiting even the first source
  row. Invalid targets now reject the whole operation. SQL, PL/SQL and
  HA tests cover the successful and rejected operations.

### I23 — Quoted column read can return a sibling value, found in I22

- Create dest(k int,"cost.v" int,v int), insert (1,10,99) and run
  SELECT * FROM dest and SELECT "cost.v" FROM dest. The wildcard
  displays 99 twice. The explicit expression returns NULL. Both
  releases do this without MERGE. The stored values remain distinct.
- The lexer emits QuotedIdent but atom only handles Ident for a column.
  Wildcard expansion builds DEST.cost.v and the last-dot lookup in
  RowCtx::slot treats V as the column. With no V sibling it returns NULL.
- Preserve quoted names through expression parsing, label selection,
  wildcard expansion and native slot binding. Verify explicit and
  wildcard projection, filters, arithmetic and same-name joins.
- Resolved no. The I22 test verifies the write independently of display.
- Resolved yes for I23. Explicit and expanded projections now preserve
  the quoted leaf in the expression key. Native binders compare it
  exactly. An additional test reproduced 10 twice for aliased tables
  carrying 10 and 55. SELECT now binds projection owners once FROM has
  established this query's aliases. The test returns 10, 55 and 65.
  General quoted table and DML case sensitivity remain partial.

### I25, observed in M39ac2g — Unknown DML destinations

- On a table with ID and QTY, run UPDATE SET qty=10,ghost=99. The
  known assignment is applied. A mixed two-table batch advanced the HA
  generation and retained both writes after a process kill. Named INSERT
  into (id,ghost) also accepts a NULL in QTY. Empty inputs mask the error.
- Update::bind filters out missing names. UPDATE FROM and INSERT paths
  skip the destination when lookup fails. Resolve all names at binding,
  including empty sources and untaken multitable destinations, and
  reject the statement before evaluating or publishing any row.

- Resolved yes for I25. Write binding now rejects an unknown destination even for empty input, untaken branches and both batch preparation APIs. Failed autocommit batches and explicit transactions preserved generation 5 and both original values after restart.

### I26, observed in M39ac2g — Shadowing a resident table

- Create ACCOUNTS with balance 100. Run WITH accounts AS (SELECT 42 AS
  balance FROM dual) SELECT * FROM accounts. A subsequent SELECT from
  ACCOUNTS returns ORA-00942.
- general_rows drops all matching tables on entry and again on exit.
  Scope materialization to this query and keep the original catalog
  intact on both success and failure.
- Durable reproduction confirmed. Begin a transaction, run the shadowing
  SELECT, insert into an unrelated audit table, commit and kill the
  primary. Generation 5 recovers the audit row with ACCOUNTS missing.
  A registered view or synonym can also win over the temporary name.
  parse_with appends WITH inputs after dependent inline views.
- Resolved yes for I26. The query snapshot shares resident table storage.
  Explicit bindings precede view resolution and shadow synonyms locally.
  The live transaction recovered the committed audit row and balance
  100 after SIGKILL. Existing damaged snapshots need independent recovery.

### I27, observed in M39ac2g and I25 — Slow last durable run

- Run the two frozen independent-commit suites in order A then B,
  each with one, two and four clients. The final run B/4 achieved
  34.07 then 33.74 requests/s while the other runs exceeded 45.
- Root cause open. Neither run reported a serialization conflict.
  Seed, concurrency, run order and publication latency are confounded.
- Repeat with the order reversed and trace snapshot, durable flush
  and admission time separately before changing writer scheduling.
- Resolved no. All recovered states and acknowledged replies matched.
- Reversed the seed order on 84f44f4. B reached 33.58, 33.94 and
  46.23 requests/s at one, two and four clients. A reached 46.53,
  45.47 and 41.66. The slowdown did not stay with four clients or
  with the last run. Root cause remains open. The recovery assertions
  passed throughout.

### I28, observed in M39ac2h — Single-worker release cost

- Reproduce by alternating the two prepared batch-1 binaries over
  both frozen traces, pinned separately to CPUs 2 and 44. Forty
  pairs per case yielded 27 wins of 160 and a median −1.48%.
- The allocation savings are verified. Grouping defers expression
  destruction to worker exit, with a measured 45 µs cleanup on the
  four-worker STOCK lane. Its contribution to the one-worker change
  has yet to be isolated.
- Test consuming each range in native execution order and dropping
  it before the next update while keeping the same backing allocation.
- Resolved no. Both versions pass read, final state and recovery checks.
- M39ac2i experiment. Immediate destruction through Vec::IntoIter
  lost 0.62% with one worker and 0.74% with four against grouped
  cleanup. No adoption. Separate shared expression ownership and
  argument access from the cost of advancing the iterator.
- M39ac2j. A 576-run control used identical inputs across all three
  layouts. One worker improved 0.80% from grouped but still lost
  1.30% to the original, including losses of 2.36% and 2.61% on B.
  Four-worker direction varied between the two comparison runs.
  I28 remains open. The new binding memory reduction is independent
  of those timing results.

### M39ac2j follow-up on I16 and I27

- I16. Reproduce with paired 1,024-row scans in both relative orders.
  Cold projections took 4.90% and 4.68% longer, reused projections
  6.14% and 5.14% longer. The compact binary tests the binding tag
  twice on shared dispatch. Test binding after dispatch and remeasure
  before attributing the entire change. Resolved no.
- I27. Seed B at two and four clients fell to 31.71 and 29.01 mixed
  requests/s. A separate fsync trace reached 44.56 and 42.57.
  Sync intervals spanned about three quarters of traced elapsed time.
  The exact cause of the variation remains unknown. Preserve all
  durability barriers and collect stage timings on a slow case.
  Resolved no. All nine independent recovery runs matched.

### M39ac2l retest of I16 and I28

- I16 remains open. Run costs.sh rows on 74fc78a and the consecutive
  pair build for 1,024 rows on CPUs 2 and 44. In two orders, preparing
  the output on first use took 3.11% and 3.65% longer, and reusing the
  output took 2.31% and 1.59% longer. Full-table UPDATE was within
  0.25%. Frame::candidate now tests the outer tag before the slice
  pointer. Whole-table scans skip the second test. The frame also moved
  the output field. Neither change by itself establishes the cause.
- I28 no longer reproduced on these two frozen traces. In 96 balanced
  pairs, one-worker SQL exceeded 84f44f4 by 1.47% and 74fc78a by 2.58%.
  The gain includes reduced initial ORDER_LINE indexing. Keep separate
  controls for worker cleanup and for scans without a paired index.
- I27 remains open. B/4 again had the lowest mixed rate, 38.62
  requests/s with 218.43 ms p99. The five other cases reached
  45.66–46.46. No serialization conflicts occurred. Collect stage
  timings on the slow run itself before changing publication.

### M39ac2m — I16 and worker timing

- Reproduce I16 with the same 1,024-row projection fixture on CPUs 2
  and 44. Against 2bb9a40 this change reduced first-use time by
  1.81–2.09% and reused time by 0.30–0.34%. The reused differences
  are small with only 13 and 12 wins per 24 pairs. The prior loss
  remains unresolved. The often-repeated input-name check was real
  on both warehouse traces. The time it cost cannot explain the
  entire change to full scans.
- One-worker throughput gained 1.17% in each comparison to 2bb9a40.
  The earlier one-worker deficit against 84f44f4 was not independently
  retested in this round. Four-worker trials varied by placement.
- I16 crossover. Link the two release libraries against both the
  standard rows driver and its 1,024-row projection-only variant.
  Rotate all four binaries in all 24 orders on CPUs 2 and 44.
  The standard first/reuse comparisons saved 2.11/0.89%. The narrower
  ones lost 4.61/6.04%. The literal-only case also lost time despite
  using no named inputs. Separate prior queries and allocator state
  from binary layout by varying the sequence in a single executable.
  Root cause unresolved.
- I27 remains open. Untraced B/2 and B/4 fell to 32.04 and 31.64.
  Traced runs reached 41.60 and 41.20. The union of replica, manifest
  and root sync intervals took 70.1% and 69.6% of traced time.
  Capture stage durations inside the process over multiple sequences
  to identify slow samples without a syscall tracer.

### I27 stage attribution in M40n

- In a disposable instrumented build, replay A, B, B and A with
  one, two and four clients each. Sum intervals for the 400 sequential
  writers only. The first A/4 to B/4 change was +5.732 s wall and
  +5.736 s across replica sync, temporary publication and root sync.
  The second A/1 also slowed. Admission waits overlapped the writer.
- Group the private temporary marker with the final replica syncs when
  names are durable. This removes an ordered wait while preserving
  every fsync and the rename boundary.
- Resolved in part. The slow phase is identified. The cause of
  variation within storage syncs and its generality across devices
  remain open. Measure on the deployment storage before sizing.

### M39ac2o follow-up on I16 and warehouse variance

- Reproduce by varying the prefix at runtime before the 1,024-row
  mixed projection in costs/rows.rs. Compare isolated, reads, lookups
  including point writes, both, and all sizes. Reuse the same buffer.
  The first call had a median 264 minor faults in the first two cases
  and zero after the lookup prefix. Reuse had zero in every case.
- First-use cause partly identified. The normal driver favored the
  fused build for projection while the order-controlled driver showed
  a 2.68–6.25% reuse penalty. This is independent of first-touch
  faults. Inspect layout and generated projection and formatting code
  before attributing a cause. No projection change adopted. Resolved no.
- M39ac2o warehouse throughput changed by −0.35% across 180 pairs.
  Repeat against two byte-identical executables in all relative orders.
  The two copies differed by −0.88% at one worker and −0.48% at four.
  Treat that small difference as inconclusive. Recheck all-rejected
  scans (+0.79%) alongside actual writes. Root cause unresolved.

### M39ac2p follow-up on I16 and warehouse timing

- Reproduce with paired cost runs at 1,024 rows on CPUs 2 and 44.
  Formatting alone cost 10.40% more while the reused projection took
  5.52% less time. Formatting code did not change. The cause remains
  unverified. Repeat with identical executables and fixture prefixes
  before attributing a regression. Resolved no.
- Run both frozen traces at one, two and four workers against
  8cd1d61. Shorter indexed write times did not establish a total
  throughput gain. The 900-statement worker often finished last.
  Separate table-group costs, worker cleanup and scheduling variation
  before altering worker assignment. Resolved no.
- Rotate the eight table groups through each starting position and
  replay HISTORY separately. Its 100 appends took 22.23 versus
  21.73 µs, a paired 2.70% increase. HISTORY has no index to reuse.
  Cause unknown. Check repeatability with matched append-only and
  identical-binary controls before changing that path. Resolved no.

### M39ac2q verification of I11 and I18

- Reproduced on the measured release using T(id number, priority
  number, label varchar2(32)). SELECT label FROM t WHERE id>1 ORDER BY
  priority reports ORA-00904. Adding priority to the projection works.
  Selecting label with ORDER BY id DESC FETCH FIRST 1 ROWS ONLY fails
  with or without a WHERE clause. An output alias and ordinal 1 work.
- Both the direct and general binders call resolve_order with only
  the output labels. Bind eligible source keys independently of reply
  width. Preserve alias and ordinal precedence, ties, NULLs and DISTINCT
  restrictions. Resolved no. I11 and I18 describe the same deficiency.

### I29 — Two-dimensional build cost after constant-key reuse, M39ac2q

- Run both grid builders on the same final warehouse rows in alternating
  order, 128 pairs per index in each of 24 processes. The four true
  two-coordinate builds took 0.77–3.86% longer. The full ORDER_LINE
  workload was even across 64 pairs and CUSTOMER took 0.16% longer.
- The new shared builder selects both the signed origin and storage
  shape. The precise cost of the branches versus executable layout is
  unknown. Isolate a dedicated constant-key exit, compare generated
  code and both link orders, and check identical data and result sets.
  Resolved no.

### HISTORY follow-up, M39ac2q

- Run the 100 HISTORY inserts as the first prepared group and rotate
  all four executables through every order. Scoped versus 8cd1d61
  repeated the +2.74% time change, with 30/96 wins. Identical copies
  differed by 3.50% absolute at the median. This table has no probe.
  Check directory setup and worker cleanup separately before changing
  the scope rule. Cause unconfirmed. Resolved no.

### I29 follow-up, M39ac2r

- The probe validator ran once per direct input and twice per scattered
  input after the gather had proven the bounds. Disassembly confirmed
  repeated sign and upper-bound branches. Early primary-only return
  plus a distinct builder offset removed that work. The independent
  probe still rejects invalid coordinates on either axis.
- Repeat all seven layouts on the same rows with both link orders and
  all six call orders. All four two-key warm builds improved 3.82–7.49%
  over 689621d. Resolved yes for the repeated two-key build regression.
  Initial ORDER_LINE construction stayed flat (+0.03%, 48/96 wins).
  This finding does not establish a general throughput gain.

### I16 and HISTORY, M39ac2r

- Run the standard row cost driver on 1,024 rows. Fresh and reused
  projection took 8.42% and 8.83% longer. A second driver varied
  earlier operations at runtime within each executable. Its standard
  sequence changed +0.34% and −0.20%, while projecting first changed
  +2.02% and +1.21%. Prior work changes the absolute cost. It cannot
  alone explain the difference between executables. Compare generated
  and helper addresses and instruction samples in the affected driver.
  Root cause open. Resolved no.
- Rotate each of eight table groups through all positions twice per
  CPU and seed. HISTORY took 3.55% longer at the paired median, with
  22/64 wins. These inserts bypass the changed builder. Isolate
  append, allocation and reply costs before modifying that path.
  Root cause open. Resolved no.

### I11 and I18 — M39ac2s resolution

- Reproduced the filtered and unfiltered cases, both with and without
  FETCH FIRST. Both binders saw output labels only. The parser dropped
  owners. Keep the owner through binding, use physical offsets in the
  native position sorter, and retain general sort keys through fetch
  without exposing them to the caller. Resolved yes for source columns.
  The separate I6 limitation for arbitrary expressions remains.
- Additional regression cases. A bare right SELECT consumed compound
  ordering, literal text could become a column, and SQL NULL tied with
  the string 'NULL'. Scope the clause at the set boundary, exclude
  literals and reuse the sort comparator for ties. Resolved yes.

### I30 — Oracle cursor declaration order, observed during M39ac2s

- Reproduce with DECLARE CURSOR q IS SELECT 1 FROM dual; x NUMBER;
  BEGIN OPEN q; FETCH q INTO x; CLOSE q; END; and the equivalent using
  an ordered table. OPEN fails with ORA-01001 on the prior and new
  release. The reversed declaration q CURSOR IS works.
- The declaration parser consumes a name before checking CURSOR.
  Existing cursor tests use the reversed spelling, bypassing the defect.
  Parse the standard prefix first, preserve existing programs, and
  check native cursor lifetime, attributes, nested shadowing and
  compound ordering. Resolved yes for nonparameterized cursors in
  M39ac2t. IS after the name distinguishes the prefix from a variable
  named cursor. Both forms generate the same native operations.

### I31 — Compound catalog incompatibility after 08b8e8f

- On cab47a5 create JOBS, insert two rows, define a UNION ALL view
  and a synonym. Kill the isolated primary. Start 08b8e8f against the
  same directory. It fails to decode a boolean with value 4.
- Bincode encodes fields sequentially. Reading three extra fields
  consumed bytes belonging to the following catalog entries. Restore
  the original Compound variant. Keep extended result limits in a
  distinct appended variant and round-trip the old bytes. Resolved yes
  in M39ac2s1. The frozen catalog re-encodes exactly. Cold restarts
  preserved views and synonyms across the upgrade and common forms
  across a downgrade. Keep 08b8e8f out of deployment. All readers
  must support QueryTail before storing that new variant.

### I32 — Procedure calls without parentheses, M39ac2t

- Create procedure pc without arguments. BEGIN pc; END; gives ORA-00900
  while BEGIN pc(); END; enters the procedure. This also occurs on
  f7352eb. parse_identifier_statement recognizes a call only when it
  sees an opening parenthesis. Bind a declared routine followed by a
  semicolon through the existing native call path and test unknown
  names and required arguments. Resolved no.

### I33 — Quoted PL/SQL scalar references, M39ac2t

- DECLARE "CURSOR" VARCHAR2(8):='quoted'; BEGIN
  DBMS_OUTPUT.PUT_LINE("CURSOR"); END; prints an empty string on
  f7352eb and the new build. The parser preserves SQL quoting on
  references but stores an unquoted declaration name. Frame::column
  passes the encoded name to PlEnv::lookup. Bind quoted scalar names
  consistently and test case-sensitive names and collisions. Resolved no.

### I34 — Single-worker prepared SQL timing, M39ac2t

- Compare both frozen seeds on CPUs 2 and 44 against two identical
  copies of f7352eb in all six orders twice. The corrected runner won
  only 7/48 one-worker triples and the median change was −0.93%.
  Two- and four-worker differences were within typical copy variation.
- Cause unresolved. No PL/SQL declaration executes on these traces.
  Compare the same linked code with input-selectable controls, inspect
  emitted worker bytes and isolate per-table cost before attributing
  the timing change to a specific path. Resolved no.

### I35 — Four-worker variation on CPUs 2–5, M39ac2u

- Run the second seed with four workers on CPUs 2–5, comparing
  9650a8c and the borrowed read implementation. The 15 paired
  runs moved −2.69%. Compare all permutations against two identical
  copies of the old release twice. The corrected executable won
  3/12 triples with a median −3.79%, while the absolute difference
  between identical copies was 5.01%. On CPUs 44–47 the paired change
  was positive in both comparisons.
- Cause unknown. Isolate worker startup and per-lane execution under
  the same CPU mask, compare placement and context-switch counts and
  retain the exact output and final-state checks. Resolved no.

### I36 — Mixed write and formatting controls, M39ac2u

- Compare 9650a8c and the borrowed read release with the 1,024-row
  unmetered cost driver on CPUs 2 and 44. The mixed INSERT/UPDATE
  fixture took 1.63% longer with 0/24 wins. Formatting existing
  results took 12.80% longer with 3/24 wins. The combined text path
  took 10.92% less time with 24/24 wins. Isolated HISTORY took 2.72%
  longer (16/64 wins) and remains open.
- Cause unknown. The write-only case does not run a SELECT and
  its copy counts stayed unchanged. Isolate the formatting and write
  sites in the same binary, measure per-table costs and test both
  link orders before making a causal claim. Resolved no.

### I34 — Throughput recovery in M39ac2u

- Compare the pre-cursor, cursor and borrowed read releases on both
  seeds in all six orders four times per placement. The new release
  exceeded f7352eb by 1.21% in 96 matched triples, with 83 wins.
  Both placements gained. Resolved yes for the performance loss.
  The exact cause of the earlier 0.93% shift remains uncertain.

### I37 — Separate ORDERS time, M39ac2w

- Run the prior and revised single-worker table replays on both
  seeds and CPUs 2 and 44, rotating all eight table orders. The 500
  ORDERS statements took 4.63% longer in the revised link (1/64 wins).
  HISTORY also took 2.94% longer (13/64 wins, tracked in I36).
- Cause unknown. ORDERS has no eligible grouped count predicate.
  Check the primary buckets, latest-order probes, sorting and
  update costs against both links and an unchanged control. Keep
  byte-for-byte reply and final-table checks. Resolved no.
- Repeat all executions at a common pathname and use two copies
  of the baseline in six orders. Of 96 comparisons ORDERS improved
  only once, with a median 4.68% slowdown versus a 1.62% absolute
  difference between controls. Filename variation does not account
  for this result. The responsible operation is still unknown.

### I37 — Pending-order recovery in M39ac2x

- Compared both saved binaries with NULL-first emission in 96
  matched triples. ORDERS took 8.62% less time than 27841ef and
  7.26% less than 55973cf, winning all pairs. The search used
  to compare both keys before rejecting a completed order. The
  original regression between older binaries did not reproduce
  after separating the three phases. Resolved yes for throughput.
  The cause of that earlier shift between links is uncertain.

### I38 — Isolated table variations after NULL guards, M39ac2x

- Replay the eight verified groups with 55973cf and the current
  release, varying table order, seed and CPU. STOCK took 4.78%
  longer, DISTRICT 5.81%, CUSTOMER 2.28% and WAREHOUSE 7.00%
  versus 55973cf. No affected group uses the new guard. Changing
  only the expression order on 55973cf kept those timings within
  0.4% of the baseline.
- Cause unknown. Recheck both link orders, split key construction
  from update and cleanup, and compare counters within a single
  executable before assigning a cause. Resolved no.

### I38 — Follow-up in M39ac2y

- Across 96 triples, elapsed time fell versus 0f2b598 for STOCK,
  DISTRICT, CUSTOMER and WAREHOUSE by 3.47%, 4.94%, 0.92% and
  6.50%. Against 55973cf the changes were +1.15%, +0.97%, +0.70%
  and −0.01%. Observed 536 fewer copied bytes on each UPDATE.
  This does not explain all differences across builds. Resolved no.

### I39 — Isolated ITEM time, M39ac2y

- Reproduce with the 1,000 ITEM reads from the frozen input, varying
  seed, starting table and CPU. Elapsed time rose 2.91% in the
  paired run and 2.52% against 0f2b598 in the three-way comparison.
- Cause unknown. Allocations and memcpy totals matched. The SELECT
  callback, candidate, run, matches, probe_group and lookup_index
  instructions matched after normalizing targets and relative data
  addresses. Check instruction placement and formatting separately
  with a common binary before attributing the effect. Resolved no.

### I40 — Single-row UPDATE staging, M39ac2y

- Run the WAREHOUSE group with its primary key and one row.
  The group allocates 912 times for 100 updates. Substituting a
  NOT NULL constraint in a diagnostic copy leaves 12 allocations.
- The numeric key index skips small tables, forcing a candidate
  row clone even when there is no other row. Six unchanged strings
  account for 600 of the extra allocations. Prove uniqueness by
  cardinality under the current version borrow, keep required and
  row-level checks and exercise rollback and table growth. Resolved no.

### I41 — Parent edits can orphan children in standalone SQL, M39ac2z

- In the volatile CLI create parent(id primary key) and child(pid
  references parent(id)), insert 5 into both, then change the parent
  key to 9 or delete it. Both the previously measured 674e9a9 and
  the current implementation allow the orphan. An explicit local
  COMMIT returned success on 674e9a9.
- Direct SQL validates the changed row's outgoing references.
  The local publish path omits the HA transaction's final child
  validation. Share that check and protect standalone autocommit
  from publishing an invalid candidate. Test repair before commit,
  rollback, child NULLs and the current HA behavior. Resolved no.

### I40 — Resolved in M39ac2z

- Replayed 100 WAREHOUSE payments on both original inputs with
  the primary key. Checking live cardinality before collecting
  possible conflicts reduced allocations from 912 to 12 and bytes
  from 58,592 to 10,792. No storage changes for untouched fields.
  Adding a second row in the same batch reenabled duplicate checks
  and the failed batch restored both tables. Resolved yes.

### I42 — Local JSON drops foreign-key metadata, M39ac2z

- Create parent and child tables with a reference in a fresh
  standalone -d directory. Insert a valid pair. Close the shell,
  reopen the directory and insert a child with an absent parent.
  The insert succeeds. The saved child contains only column flags.
- The local JSON encoder omits table constraints and decode_table
  initializes defaults. The HA snapshot uses separate typed
  serialization. Extend local persistence with a compatible,
  validated metadata representation and restart tests. An old
  file with no declaration has no basis to infer missing keys.
  Resolved no.

### I43 — Prepared SQL timing after reference checks, M39ac3a

- Rotate both 600-request prepared workloads against 4f85067
  on CPUs 2 and 44. The median single-worker rate dropped 1.62%
  against duplicate controls, whose absolute gap was 0.76%.
- Cause unknown. The strict prepared worker does not execute the
  standalone reference check. Six normalized SELECT functions had
  identical instructions and different addresses in some cases.
  Isolate the read and write paths and check allocation sizes and
  placement without removing publication validation. Resolved no.

### I41 — Resolved in M39ac3a

- Replayed eight previously successful orphaning commands. Both builds
  now return ORA-02291 on each, preserving the two parent rows and
  child. The local CLI left the file byte-identical after four rejected
  autocommits and failed explicit COMMIT. Repair in the open transaction
  then published both new keys. Alias and PL/SQL writes also reject
  invalid edits. Direct Store::commit reports the same cause.
- Local autocommit now checks a detached candidate before saving it.
  Explicit and HA commits recheck the final state. The Docker restart
  retained both repaired keys and again rejected parent deletion.
  Resolved yes for catalogs with active foreign keys. I42 tracks
  restoration of local JSON metadata.

### I42 — Resolved in M39ac3b

Reopening the standalone file previously omitted all table constraints
and column expressions. The versioned format retains both. Two-process
tests now reject orphaning changes, duplicate composite keys and bad
CHECK values. Malformed catalogs and journals fail before startup.
Resolved yes for new files, including the table metadata part of I5.
Old omitted declarations require the original schema. The I3 scanner
was replaced. Fuzzing and resource limits still need separate evidence.

### I44 — Unbound foreign keys after DDL, M39ac3b

Rename a local key column and delete the parent. The row check formerly
treated an unresolved position as an exemption. Both memory and restarted
HA reproduced the deletion risk. Validate the complete key before scanning,
including on an empty child. Reject unsupported key-breaking DDL without
publishing its candidate. Resolved yes for the tested key bindings.

### I45 — Standalone file publication, M39ac3b

Interrupt a standalone save during db.json replacement or run two writers
on the same directory. Store::save directly writes the destination and
does not fence another process. A partial write can destroy the last
readable file. This is a code-review finding, without a forced power-loss
test on that path. Fence the directory, stage and sync the replacement,
rename and sync the directory, then inject failures at each boundary.
Use HA for durable publication in the meantime. Resolved no.

### I45 — Resolved for standalone local publication

Injected ENOSPC into the old writer after opening db.json and reproduced
loss of its acknowledged content. The writer now holds a directory lock
across load and publication. Staged write, staged file sync and rename
errors recover the old snapshot. A directory sync error after rename
returns an uncertain outcome and stops the session. Process kill and
ext4 guest power cuts recovered acknowledged transactions and discarded
unfinished work. Full snapshots remain the standalone write unit.

### I46 — TPC-H SF1 qualification, 2026-12-28 benchmark milestone

Reproduce using the [SF1 run](docs/oracle-rust-tpch-sf1-2026-12-28.md).
The generated queries hit SQL errors, worker allocation failures and a
deadline. The permitted syntax retries exposed four incorrect answers.
Q6 uses a floating-point computed bound that excludes discount 0.07.
Q3 retains its CUSTOMER × ORDERS intermediate because the WHERE join
keys are applied after the cartesian product.
See the [memory profile](docs/oracle-rust-tpch-sf1-2026-12-28.md#memory-sizing-follow-up).
The remaining operator-level resource failures and wrong answers need
individual diagnosis.

Fix exact-decimal predicate arithmetic and QGEN syntax support, then
trace row estimates and memory use through the affected operators.
Re-run qualification before publishing throughput. Resolved no.
