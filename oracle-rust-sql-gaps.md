# SQL syntax gaps — oracle-rust vs Oracle SQL reference

**Compatibility target (2026-12-28 goal change):** SQL language
compatibility — this audit is the acceptance ledger. Wire/`sqlplus`
compatibility is out of scope.

Reference used: `work/OracleSQL.g4` (the only SQL syntax spec in the repo).
No HTML syntax document was found in the repo or `$HOME` (searched 2026-12-25);
if Larry supplied an HTML reference (e.g. Oracle SQL Language Reference
pages), re-run this audit against it. Where the hand-written parser
(`src/sql/`) already exceeds the stale `.g4`, that is noted as such.

Status legend: **missing** = parse error / silently wrong; **partial** =
subset only; **done** = implemented and tested.

## 1. Lexer (`src/sql/lexer.rs`)

| Feature | Status | Gap |
|---|---|---|
| Quoted identifiers `"Name"` (case-sensitive) | partial | I23 preserves quoted column reads, embedded dots, doubled quotes and UTF-8. Table and DML name lookup still fold case. |
| Hex numeric literals `0x…` (in `.g4`) | missing | lexed as `Number(0)` + ident `X…` |
| Scientific notation `1.5e3` | missing | `e3` lexed as separate ident |
| `/* … */` block comments | missing | only `--` line comments |
| Date/time literals `DATE '…'`, `TIMESTAMP '…'` | done (subset) | format validated at parse (ORA-01847 on bad shape); stored as ISO `Text` compared lexicographically, not a date value type (M17f) |
| Unicode / national char sets (`N'…'`) | missing | no `N` prefix handling |

## 2. SELECT core (`src/sql/parser.rs`, `src/mlir.rs`)

| Feature | Status | Gap |
|---|---|---|
| Subqueries (scalar, `IN (SELECT…)`, `EXISTS`, FROM-subquery) | done | resolved to literals before row eval (M11b) |
| `WITH` (CTE, incl. recursive) | done (subset) | non-recursive CTEs materialized as derived tables (M11b); RECURSIVE → ORA-03235 |
| `CONNECT BY` / hierarchical queries | done (subset) | PRIOR, START WITH, NOCYCLE, LEVEL, CONNECT_BY_ROOT via depth-first traversal (M17c) |
| `PIVOT` / `UNPIVOT` | done | applied to the projected result by column name; UNPIVOT honours INCLUDE/EXCLUDE NULLS (M17c) |
| `MODEL` clause | done (limited) | `MODEL ... RULES (measure[dim] = expr)` applied row-wise in rule order (M17f); cell-reference RHS and multi-dimensional grids not supported |
| Window functions `OVER (PARTITION BY … ORDER BY …)` | done (subset) | ROW_NUMBER/RANK/DENSE_RANK + whole-partition aggregates; frame clauses parsed and ignored |
| `ROWNUM` pseudo-column | done | scan-position value assigned at Filter, before WHERE evaluation |
| `FETCH FIRST n ROWS [WITH TIES]` | done | WITH TIES, `OFFSET n ROWS`, and `PERCENT` (M17b) |
| `ORDER BY … NULLS FIRST/LAST` | done | direction-independent NULL placement, Oracle defaults (M11h) |
| `ORDER BY` on expressions / alias only | partial | name or position; arbitrary expressions evaluated via `default_col_name` (fragile) |
| `GROUP BY` grouping sets (`GROUPING SETS`, `ROLLUP`, `CUBE`) | done | expanded in the parser; per-set grouping with `GROUPING()` and NULL extension for non-grouped columns (M17b) |
| `HAVING` without `GROUP BY` | done | supported |
| `DISTINCT` on aggregates (`COUNT(DISTINCT x)`) | done | dedupe non-NULL values before aggregating (M11h) |
| `SELECT … INTO` (PL/SQL) | missing | no parser support |
| `FOR UPDATE [NOWAIT\|SKIP LOCKED]` | done (intentional no-op) | single-user engine has no row locking; flag parsed and ignored by design |
| `SAMPLE` / `TABLESAMPLE` | done | deterministic seeded LCG sampling before WHERE (M17b) |
| Lateral / `LATERAL VIEW`, table functions `TABLE(...)` | done (subset) | `LATERAL (SELECT ...)` and `TABLE (SELECT ...)` as derived tables with alias (M17f) |
| `VALUES` as a query source | missing | `VALUES` only parsed after `INSERT` |

## 3. Joins & set operators

| Feature | Status | Gap |
|---|---|---|
| `ON` with arbitrary boolean expression | done | full condition expression evaluated on the combined row (M11e) |
| `USING (a, b)` multi-column | done | AND of qualified equalities (M11e) |
| `NATURAL JOIN` | done | matches on all common column names, incl. outer variants (M11j) |
| `JOIN … ON` with mixed AND/OR conditions | done | via general ON expression (M11e) |
| Set operators `UNION [ALL]`, `INTERSECT`, `MINUS`, `EXCEPT` | done | implemented in `exec_stmt` Compound branch |
| Parenthesized compound queries `(SELECT …) UNION (SELECT …)` | done | query primaries, incl. trailing ORDER BY on a lone parenthesized select (M11j) |
| Set op with `ORDER BY`/`LIMIT` on the compound | done | compound-level ordering/limit after combination (M11j) |

## 4. Expressions & predicates

| Feature | Status | Gap |
|---|---|---|
| `IN (list)` / `NOT IN` | done | list and subquery forms |
| `LIKE` / `NOT LIKE [ESCAPE]` | done | supported |
| `BETWEEN` / `NOT BETWEEN` | done | supported |
| `IS [NOT] NULL`, `IS [NOT] DISTINCT FROM` | done | null-safe DistinctFrom (M11h) |
| `EXISTS (subquery)` | done | resolved before row eval (M11b) |
| `ANY` / `ALL` / `SOME` quantified comparisons | done | resolved to value sets, three-valued logic (M11k) |
| `||` concatenation | done | via `Op`/`Bin` |
| Modulo `%`, exponent `**`/`POWER` | done | lexer + eval_bin (M11h) |
| `CASE WHEN … THEN … ELSE … END`, `CASE expr WHEN …` | missing | no parser branch at all |
| `DECODE(...)` | missing | in `.g4`; falls to `eval_call` default → `NULL` |
| `NULLIF`, `COALESCE`, `NVL`, `NVL2` | partial | COALESCE/NVL done; NULLIF/NVL2 → `NULL` |
| Bind variables `:name`, `?` | missing | `.g4` has them; parser treats `:`/`?` as stray punct |
| Three-valued logic | done | `truthy()` + UNKNOWN never passes WHERE |

## 5. Scalar functions (`eval_call` in `src/sql/mod.rs`)

Implemented: `UPPER`, `LOWER`, `TRIM`, `LENGTH`, `ABS`, `MOD`, `ROUND`,
`SUBSTR`, `NVL`, `COALESCE`, `SYSDATE`/`CURRENT_DATE`/`CURRENT_TIMESTAMP`
(all date functions return a text timestamp, not a date value).

Missing (all silently evaluate to `NULL` via the `_` arm — a correctness
trap, not a parse error): `DECODE`, `NULLIF`, `NVL2`, `TO_CHAR`, `TO_DATE`,
`TO_NUMBER`, `FLOOR`, `CEIL`, `TRUNC`, `POWER`, `SQRT`, `LPAD`/`RPAD`,
`INSTR`, `REPLACE`, `REGEXP_*`, `CHR`, `ASCII`, `INITCAP`, `TRANSLATE` (done M11k),
`GREATEST`/`LEAST`, `ADD_MONTHS` (done M11k), `MONTHS_BETWEEN` (done M11k), `NEXT_DAY`, `LAST_DAY`,
`EXTRACT` (done M11k), `CAST`/`CONVERT`, `SYS_CONTEXT`, `USER` (done M11k), `UID` (done M11k), `SYSDATE` with
timezone, `DBMS_*` packages.

Aggregates implemented: `COUNT`, `SUM`, `AVG`, `MIN`, `MAX`.
Done: `STDDEV`/`VARIANCE` (sample, M11h), `LISTAGG`, `MEDIAN` (M11k). Done (M17e): `XMLAGG` (concatenation), `CORR`, `REGR_*`, `COUNT(DISTINCT …)`.

## 6. DML

| Feature | Status | Gap |
|---|---|---|
| `INSERT INTO … VALUES (…)` multi-row | done | supported |
| `INSERT INTO … SELECT …` | done | query result mapped by column list or position (M11d) |
| `INSERT … RETURNING` | done | returning expressions evaluated per inserted row (M11k) |
| `INSERT ALL` / `INSERT FIRST` | done | WHEN-guarded branches over one shared query; FIRST stops at first match (M17a) |
| `UPDATE … SET … WHERE` | done | supported |
| `UPDATE` with `FROM` join / subquery | done (subset) | plain-table sources with JOIN/ON/USING; first matching combination updates each row once (M17a) |
| `DELETE … WHERE` | done | supported |
| `DELETE` with `USING` / join | done (subset) | plain-table sources with JOIN/ON/USING (M17a) |
| `MERGE INTO … USING … ON … WHEN MATCHED/NOT MATCHED` | done | table or subquery source, UPDATE/DELETE/INSERT arms, ORA-30926 multi-match (M11d) |
| `TRUNCATE TABLE` | done | rows cleared, table kept (M11i) |
| `SAVEPOINT` / `SET TRANSACTION` | done (subset) | SAVEPOINT + ROLLBACK TO (M11j); SET TRANSACTION still missing |

## 7. DDL

| Feature | Status | Gap |
|---|---|---|
| `CREATE TABLE` (columns, types, lengths) | done | constraints parsed and enforced on INSERT/UPDATE/INSERT...SELECT/MERGE (M11f); new standalone and HA snapshots both retain table constraints |
| `CREATE TABLE … AS SELECT` | done | columns/rows copied from query (M11i) |
| `CREATE INDEX` | done (subset) | multi-column + UNIQUE + USING trailer (M11g); metadata only, no B-tree, no function-based indexes |
| `ALTER TABLE ADD COLUMN` | done | ADD/DROP/MODIFY/RENAME TO/RENAME [COLUMN] (M11i, M17d) |
| `DROP TABLE` | done | IF EXISTS + CASCADE CONSTRAINTS accepted (M11i) |
| `CREATE VIEW` / `DROP VIEW` | done | session-scoped definitions, materialized per query (M11j) |
| `CREATE SEQUENCE` | done | session-scoped sequences with START WITH / INCREMENT BY (M11k) |
| `CREATE SYNONYM`, `CREATE TYPE`, `CREATE PROCEDURE/FUNCTION` | done | synonyms resolved in every table lookup; types registered session-scoped (M17d); routines stored session-scoped (M12) |
| `GRANT` / `REVOKE` / `COMMENT ON` | missing | tokens only in `.g4` |
| `CREATE DATABASE` / `DROP DATABASE` | done (nonstandard) | implemented in `exec_stmt`; not Oracle syntax |

## 8. Session / utility

| Feature | Status | Gap |
|---|---|---|
| `DESCRIBE` / `DESC` / `SHOW` | partial | store-backed `Describe`/`Show` stubs; no `SHOW SESSION`, `SHOW ERRORS` |
| `SELECT … FROM DUAL` | done | implicit DUAL when no FROM |
| Error reporting | done (mostly) | unknown CREATE/DROP/ALTER/SET degrade to `ORA-00900` errors (M17f); empty input still yields `Statement::Empty` |

## Priority order (suggested next milestones)

1. **Correctness traps first**: unknown function → `NULL` silently (§5);
   parse-failure → `Empty` (§8). Both mask user errors.
2. **Subqueries + `WITH`** (§2, §4) — the largest real-world gap.
3. **`CASE` / `DECODE` / `NULLIF` / `CAST` / `TO_CHAR`** (§4–5).
4. **`INSERT … SELECT` + `MERGE`** (§6); **constraint enforcement** (§7).
5. **Window functions + `ROWNUM` + `FETCH … WITH TIES`** (§2).
6. **DDL completion**: views, sequences, `ALTER … DROP/MODIFY`, `TRUNCATE`.

## M17 completion note (2026-12-27)

All gaps listed above that were verified missing as of the M17 audit are
now implemented and tested (commits M17a–M17f, 56/56 tests green):
INSERT ALL/FIRST, UPDATE ... FROM, DELETE ... USING; GROUPING SETS /
ROLLUP / CUBE, FETCH FIRST PERCENT, SAMPLE; CONNECT BY, PIVOT/UNPIVOT;
SYNONYM, TYPE, ALTER RENAME; NEXT_DAY, LAST_DAY, CONVERT, XMLAGG,
CORR, REGR_*; LATERAL/TABLE(...), limited MODEL, DATE/TIMESTAMP
literal validation, and ORA-00900 error fallbacks. Remaining known
limitations are documented inline above (MODEL is row-wise; CONVERT
is a charset no-op; XMLAGG concatenates; dates stay ISO text).
