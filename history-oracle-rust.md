# oracle-rust history-oracle-rust.md — dated worklog (oldest → newest)

## 2026-12-22 — M0 `5f4e6a7`

Scaffold committed: pure-std `oracle-rust` project (binary `oracle`), CLI, TTC transport,
auth surface, from-scratch SQL engine (lexer/parser/executor/store), `.gitignore`, `oracle-rust-req.md`,
`oracle-rust-plan.md`, 3 tests green. Artifact: Oracle Database 23ai free RPM
`oracle-database-free-23ai-1.0-1.el9.x86_64.rpm` sha256 `82ef77041a2dba635f11ed08d472f9d8ca8ad41d6e6fcd179445b152e857639c`; main server binary
`dbhomeFree/bin/oracle` 522 MB, setuid, **not stripped** (symbol-rich). REA set up
(Node v24.24.0 in `work/node/`); evidence captured in `work/notes/`.

## 2026-12-22 — M1 `10a5936`

Transport + SQL engine committed: TCP listener on 1521, TTC packet layer (13-byte header,
CRC32) with greeting/login/query exchange, `extract_sql` dispatch, and the full SQL engine
over the file store with journaling. 4 tests green:
`crud_roundtrip`, `transaction_rollback`, `dual_select`, `encode_parse_roundtrip`.
`SELECT 1 AS x FROM DUAL` → `1 rows selected.` / `x` / `1` (raw client verified).

## 2026-12-22 — M2 `adb6a3f`

Docs + review committed: `docs/DESIGN.md`, `oracle-rust-exp.md` (experience + issues ledger),
`oracle-rust-review.md` (mental-trace ledger), updated `oracle-rust-plan.md`; added `transaction_rollback`
and `encode_parse_roundtrip` tests. Review reproduced and fixed two real defects (inverted
DELETE retain; `Bool(false)` treated as true) plus two decode bugs (table-name extraction,
group splitter). Raw client round-trip re-verified.
2026-12-22 — late milestones
  * 99c1a35 — feat: multi-table JOIN select support (tables: Vec<String>, FROM a JOIN b ON)
  * ae7d0b9 — chore: remove generated antlr files from tracking
  * 9da3393 — chore: ignore generated antlr output dir (work/generated)
2026-12-22 — join execution + ANTLR grammar
  * 1963c2c — feat: multi-table JOIN execution (join_on condition over primary rows, Scan carries combined rows)
  * 99c1a35 — feat: multi-table JOIN select support (tables: Vec<String>, FROM a JOIN b ON)
  * ae7d0b9 — chore: remove generated antlr files from tracking
  * 9da3393 — chore: ignore generated antlr output dir (work/generated)

## 2026-12-23 — M10 `1637047`

SQL surface completion committed: lexer (identifier uppercasing, Op vs Punct
token kinds, '' doubling), parser rewrite (DISTINCT, aliases, INNER/LEFT/
RIGHT/FULL/CROSS JOIN ON/USING, IN/LIKE ESCAPE/BETWEEN/IS NULL, NOT, AND/OR,
GROUP BY/HAVING, multi-key ORDER BY, LIMIT + FETCH FIRST, FOR UPDATE parse,
UNION/INTERSECT/MINUS/EXCEPT with ALL, constraint-trailer CREATE TABLE,
INSERT column lists, subquery/WITH rejected with ORA-style errors), executor
(3-valued logic, LIKE matcher, aggregates COUNT/SUM/AVG/MIN/MAX, DISTINCT,
multiset set ops, scalar functions, real DESCRIBE/SHOW), IR (join-kind-aware
base rows with NULL-extension, qualified refs, GroupBy op, ORDER BY resolution,
recursive compound queries), store (DATE tycode 3, parse_col field-consumption
fix, phantom-group decode fix). 7 defects found and fixed during desk-check and
the test loop (oracle-rust-review.md M10 ledger). 16/16 tests green. Grounded in the
Oracle 23ai SQL Language Reference (SELECT / Conditions / Set Operators).

## 2026-12-27 — M11–M17, benchmarks, docs refresh

M11a–l (correctness traps, subqueries/CTEs, window functions, MERGE,
constraints, indexes, DDL completion, ANY/ALL, sequences, REGEXP_*),
M12 PL/SQL interpreter, M13 expression MLIR, M14 x86-64 JIT,
M15 PL/SQL statement codegen, M16 PL/SQL CASE, TPC-H/TPC-C harnesses
(Q1/Q5/Q6/Q12/Q22 all ok; TPC-C 600/600), M17a–f SQL gap closure
(INSERT ALL/FIRST, grouping sets, CONNECT BY, PIVOT/UNPIVOT, SYNONYM/
TYPE, date/aggregate functions, LATERAL/TABLE(), limited MODEL,
ORA-00900 fallbacks), and doc naming corrected to `oracle-rust-*`.
56/56 tests green. Then `oracle-rust-req.md` and `oracle-rust-plan.md`
rewritten to the M17 state, `oracle-rust-issues.md` created (9 open
issues, I1–I9), and `oracle-rust-handoff.md` written for the CTO.
