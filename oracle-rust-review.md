# oracle-rust-review.md — Mental-trace code review (Oracle DBMS Rust clone)

Gate order (per `~/projs/AGENTS.md`): trace execution of all modified code, list defects,
reproduce suspected issues with tests, resolve, update this ledger.

## Traced paths and callers/callees

1. **`main.rs` → `Server::new` → `init_users` → `store::mutate/commit`**
   - `Server::new` parses port/datadir, builds `Store::new(root)` (creates dir), loads db,
   then `init_users` mutates the store to seed `ORACLE_USERS` and commits. Callee: `Store::mutate`
     → `begin` (journal snapshot) → `save` (encode_db) → `commit` (journal=None, save).
   - **Potential defect:** `init_users` always re-runs `mutate` even if users already exist;
     `mutate` snapshots the whole db each time — benign for a fresh server, but a repeated
     start would rewrite the journal. Resolved in code by the `is_none()` guard on
     `ORACLE_USERS`.
2. **`net.rs::run` → `handle_conn` (per connection)**
   - accept loop assigns `sid` via atomic, spawns `handle_conn(stream, sid, store)`.
   - writes `greeting_packet(sid)`; loops `read_packet` (13-byte header, len-13 body, payload
     = body[13:-4]); kind 0x01 → `auth::parse_login_packet` (finds `UID=` in CONNECT_DATA)
     → `auth::check` → ACK packet kind 0x00; kind 0x03 → `extract_sql` → `sql::run_sql_with`
     → result packet kind 0x03; other kinds → ACK.
   - **Potential defect:** `extract_sql` scans for the first SQL keyword anywhere in the
     payload, including inside binary/obfuscated login payloads; a login packet containing
     the text `SELECT` in a string could be misread as a query. Mitigated by gating on
     `pkt.kind == 0x03` before extraction (kind check happens first).
   - **Potential defect:** `read_packet` returns `Ok(None)` on any truncated frame, closing the
     session silently; a TCP half-close mid-packet kills the session. Documented as intended
     EOF behavior; a resume/journal re-connect feature is future work.
3. **`ttc.rs::encode` / `crc32`**
   - `encode` builds len(2)+kind(1)+sid(4)+seq(4)+reserved(2)+payload+crc32BE over the
     pre-crc bytes; `read_packet` mirrors it and verifies nothing (trusts peer).
   - `crc32` is a from-scratch tableless CRC32 (poly 0xEDB88320, reflected, init/xorout
     FFFFFFFF). Verified: client/server round-trip `crc_ok: true`, and `test_server.py`
     asserts `crc_ok` on every packet.
   - **Potential defect:** no length-field sanity beyond `len >= 13 && <= 16MB`; a peer can
     send a huge len and force a large allocation. Mitigated by the 16MB cap.
4. **`store.rs` encode/parse**
   - `encode_db` → `{ "table": {"name":..,"cols":[[name,ty,len],..],"rows":[[..],..]} }`.
   - `parse_db` scanner: skip to `"`, read key, expect `:`, expect `{`, brace-count to the
     matching `}` (braces only — arrays/strings with braces could break it), `decode_table`.
   - `decode_table` → `split_top_level_groups` (bracket-balanced, comma-splits at depth 0),
     `parse_col`, `parse_row` (splits on depth-0 commas; values with commas in strings are
     mis-split — edge case, not fuzz-tested).
   - **Defect fixed this milestone:** name extraction (`\"name\"` value slice) was off by one
     and initially returned `""`; also `split_top_level_groups` re-pushed groups on close.
     Both fixed and covered by `store_tests::encode_parse_roundtrip` + `crud_roundtrip`
     persistence check.
5. **`sql/mod.rs` exec**
   - `run_sql_with` lexes+parses then `exec_stmt`. `exec_stmt` matches statements; SELECT builds
     a `RowCtx { cols, vals }` for `eval`; WHERE uses `truthy(eval(...))`; ORDER BY sorts on
     the column index with `cmp_val`; INSERT matches columns by name or position; UPDATE/DELETE
     use `matches_condition` (Some(expr) → eval, None → true).
   - **Defect fixed:** `truthy` initially treated `Bool(false)` as true (Int(0)/Null only),
     so `DELETE ... WHERE id=1` deleted everything; fixed to return false for `Bool(false)`.
   - **Defect fixed:** DELETE retain closure was inverted (kept matching rows); flipped to
     delete matching rows. Both caught by `crud_roundtrip` / `transaction_rollback`.
6. **`auth.rs`**
   - `parse_login_packet` uppercases text, finds `UID=`, extracts until `)`; `check` compares
     uppercased user against `DEFAULT_USERS` (SYS/ORACLE, SYSTEM/SYSTEM, SCOTT/TIGER, OE/OE,
     HR/HR, APPS/MANAGER) — constant-time, no store read.

## Reproduced and resolved issues (from tests)

- `crud_roundtrip`: insert/select/update/delete/persist — initially failed on inverted
  DELETE retain and `Bool(false)` truthiness; both fixed and now green.
- `transaction_rollback`: journal snapshot restore after an uncommitted mutation — green.
- `encode_parse_roundtrip`: file encode/decode round-trip incl. name extraction — green.

## Remaining known defects (oracle-rust-exp.md)

- TTC greeting checksum vs sqlplus (ORA-12569) — not yet reproduced; multi-milestone.
- `extract_sql`/`parse_db` string-content edge cases — open, documented.

## M10 (2026-12-23) — SQL surface completion: mental-trace review

Traced lexer → parser → executor → store end-to-end for every new construct
before compiling (desk-check stated in chat), then again per failing test.

Defects found and fixed during the M10 desk-check / test loop:

1. **Lexer token kinds (latent, pre-M10).** `(`, `)`, `,`, `.` were emitted as
   `Punct` while `=`, `<`, `>`, `*`, `/`, `+`, `-` were not emitted as `Op` at
   all. The old parser called `eat_op("(")` / `eat_op(",")`, which never
   matched, so paren/comma/equality plumbing was dead on the text path (the
   old tests bypassed it via direct AST construction). Fixed: operators are
   `Op`, structural punctuation stays `Punct`; parser consumes both kinds.
2. **`parse_like` / `parse_between` did not consume their keyword.** The
   `predicate()` loop checked `is_kw("LIKE")` (non-consuming) then called
   `parse_like`, whose first `additive()` ate the `LIKE` token as a column
   reference (`pattern: Col("LIKE")`), orphaning the `'a%'` literal → pattern
   evaluated NULL → 0 rows. Same for `BETWEEN`. Fixed by `eat_kw` at the top
   of both (idempotent, so the NOT-branch callers are unaffected). Found via
   `surface_conditions` failure + an AST-dump debug test.
3. **`atom()` used `at_op("(")` for call detection.** `(` is `Punct`, so
   `COUNT(*)` never parsed as a call and derailed `FROM` (query fell back to
   DUAL → "1 rows selected / NULL"). Fixed to `at_punct('(')`.
4. **`parse_in` subquery skip no-op'd.** `skip_parens()` re-eats `(`, but
   `parse_in` had already consumed it, so the subquery body was not skipped
   and `Statement::Error` never fired. Fixed with an inline depth-skip in both
   `parse_in` and the scalar-subquery `atom()` arm.
5. **`store::parse_col` field consumption.** The if/else-if tycode chain
   called `parts.next()` twice, consuming the length field as a second tycode
   probe → Float columns decoded as Text with len lost. Fixed to a single
   `match` on the tycode field.
6. **`store::split_top_level_groups` phantom groups.** It emitted an empty
   group for each separator comma; `decode_table` pushed a phantom column/row
   per comma, shifting every positional decode after a store reload (DATE
   column read back as NULL). Fixed by skipping empty groups.
7. **`mlir::expand_select` NULL fallback.** Direct-AST statements carrying
   column names without a matching `select_exprs` vector projected
   `Lit(Null)`. Fixed to fall back to `Expr::Col(name)`.

Callers/callees re-traced: `exec_stmt` → `mlir::execute_select` →
`select_rows` → `build_base`/`expand_select`/`execute_ops` →
`sql::eval`/`eval_group_expr`/`eval_agg` → `RowCtx::lookup`; compound
queries recurse through `select_rows` + `sql::combine_sets`. Store
round-trip re-verified by `encode_parse_roundtrip` and the DATE persistence
assertion in `surface_dates_and_scalars`.

Status: 16/16 lib tests green (4 original + 6 M10 surface + sqlparser
interop + native differential + auth/store round-trips).

## M11a — correctness traps, lexer, CASE/DECODE/CAST/functions

Mental trace (all callers/callees):
- `lexer::tokens` — new branches: quoted identifiers (`Tok::QuotedIdent`),
  `/* */` block comments, hex `0x…` (placed before the digit branch so `0`
  does not win), exponent suffix on decimal numbers. No existing token kind
  changed; `Display` updated for the new variant.
- `parser::ident` now accepts `QuotedIdent` (case preserved) — affects table,
  column and alias parsing uniformly; lookups remain case-insensitive
  (documented simplification).
- `Parser::parse` — a `Statement::Error` from `parse_stmt` is returned before
  the trailing-token check; otherwise trailing tokens yield ORA-00911 and an
  unknown leading keyword yields ORA-00900 (previously `Statement::Empty`).
- `atom` — `CASE` (searched/simple), `CAST(expr AS type)`, `:name`/`?` binds
  (evaluate to NULL; no binding source exists in this clone), and a
  `KNOWN_FUNCTIONS` gate: unknown calls set `self.err` (ORA-00904) instead of
  silently evaluating to NULL.
- `eval` — `Case` (simple form compares with `cmp_val`, NULL never matches),
  `Cast` (NUMBER/FLOAT/VARCHAR2/DATE family), `Bind` -> NULL.
- `eval_call` — added DECODE (NULL matches NULL, default on odd arg count),
  NULLIF, NVL2, FLOOR, CEIL, TRUNC, POWER, SQRT, LPAD/RPAD, INSTR, REPLACE,
  GREATEST/LEAST, CHR, ASCII, INITCAP, TO_CHAR/TO_NUMBER/TO_DATE.
  `SYSTIMESTAMP` now in the date-function arm.
- `eval_group_expr` — removed the blanket `Call => Null` arm so scalar
  functions in GROUP BY projections evaluate on the group's first row.
- Tests: `m11_case_decode_and_functions`, `m11_unknown_function_and_junk_are_errors`
  (20/20 green). Callers of `eval`/`eval_call` unchanged in signature.

## M11b — subqueries, derived tables, CTEs

Mental trace:
- AST: `Expr::Subquery` / `InSubquery` / `Exists`; `Statement::Select.derived`
  (name + defining query). All Select constructions updated (parser + tests).
- Parser: `parse_select_query` factors the set-operator chain out of
  `parse_stmt` so subqueries/CTEs reuse it; `atom` '(' SELECT → Subquery;
  `parse_in` SELECT → InSubquery; `predicate` EXISTS; `parse_table_source`
  handles `(SELECT ...) alias` in all FROM/JOIN positions; `parse_with`
  attaches CTEs to the main query's `derived` list (recursive rejected).
- Executor: `select_rows` materializes `derived` tables into the store in
  definition order and removes them on every exit path (closure-wrapped).
  `resolve_subqueries` rewrites Subquery/InSubquery/Exists into literals
  before row evaluation (eval has no store access); scalar subqueries
  enforce single row/column (ORA-01427/01425). Unresolved subqueries in
  INSERT/UPDATE/DELETE still evaluate to NULL (eval arm).
- Tests: `m11_subqueries_and_ctes` (scalar, IN, EXISTS, derived, WITH,
  multi-row error); updated `surface_insert_cols_describe_show_error`
  (IN subquery now succeeds). 21/21 green.

## M11c — window functions, ROWNUM, FETCH FIRST ... WITH TIES / OFFSET

Mental trace:
- AST: `Expr::Window { func, args, partition_by, order_by }` (frame clauses
  parsed and ignored — whole-partition approximation); `Select.offset`,
  `Select.fetch_with_ties`.
- Parser: `OVER (...)` after a call in `atom`; `OFFSET n ROWS` then
  `FETCH FIRST n ROWS WITH|ONLY TIES` in `parse_select` tail. `ROW_NUMBER`
  and `RANK` added to `KNOWN_FUNCTIONS` so they are not flagged ORA-00904.
- Executor: when a projection contains a window call and there is no GROUP
  BY, `select_rows` projects manually after Scan+Filter: `compute_window_values`
  sorts each partition by the OVER ORDER BY and assigns ROW_NUMBER/RANK/
  DENSE_RANK (ties on all order keys) or whole-partition aggregate values;
  `substitute_windows` swaps window expressions for literals. `execute_ops`
  carries a parallel `rownum` vector, assigned at Filter from scan position
  (pre-WHERE position, per Oracle's "first rows seen" semantics, matching
  `ROWNUM < n`). `OpKind::Fetch` replaces Limit: skip offset, keep limit,
  and with ties extend while ORDER BY keys equal the last kept row.
- Tests: `m11_window_rownum_fetch` — ROW_NUMBER partitioned, partition
  SUM, RANK ties, ROWNUM < 3, WITH TIES (2 rows), OFFSET+FETCH. 22/22 green.

## M11d — MERGE and INSERT ... SELECT

Mental trace:
- AST: `Statement::InsertSelect(table, cols, query)`; `Statement::Merge`
  with `MergeSource::{Table, Query}` (table name or `(SELECT ...)`), target /
  source aliases, `on`, optional matched assigns, optional matched
  `DELETE WHERE`, optional `NOT MATCHED` insert.
- Parser: INSERT now branches on VALUES vs SELECT/WITH; `parse_merge` handles
  `ON (cond)` or bare condition, UPDATE ... SET loop, `DELETE WHERE`, and
  `INSERT [(cols)] VALUES (...)` for the not-matched arm.
- Executor: `exec_insert_select` runs `select_rows` then maps rows by
  column list (name) or positionally, NULL-filling unmapped columns.
  `exec_merge` clones the target rows and works on the clone: for each
  source row it builds a combined target+source `RowCtx` (alias-tagged
  `tables` vec, so `t.id = s.id` resolves qualified), takes the first ON
  match, applies UPDATE SET then optional DELETE WHERE (delete condition
  evaluated against the post-update row), else inserts. A second source row
  matching an already-matched target returns ORA-30926 and writes nothing.
  Only on success are the cloned rows written back under one `begin`/`commit`.
- Tests: `m11_merge_and_insert_select` (update+insert, DELETE WHERE,
  INSERT ... SELECT with column list). 23/23 green.

## M11e — general ON expressions, multi-column USING

Mental trace:
- AST: `JoinSpec.on_expr: Option<Expr>` — a general boolean condition used
  when present, replacing the single `lhs_col = rhs_col` fast path.
- Parser: `ON` now parses a full `condition()` (AND/OR, ranges, function
  calls). `USING (a, b, ...)` with one column keeps the old equality path;
  with several columns it builds an AND of qualified equalities between the
  previous table and the new right table.
- Executor (`build_base`): when `on_expr` is present, each candidate pair is
  tested by evaluating the expression on the combined row with alias-tagged
  `combined_defs`/`combined_tabs`; three-valued logic applies (UNKNOWN does
  not join). The legacy equality path is unchanged when no `on_expr`.
- Tests: `m11_general_on_and_using_multi` — `ON ... AND d.id < 2`,
  `ON ... OR ...`, multi-column `USING (x, y)`. 24/24 green.

## M11f — CREATE TABLE constraint parsing and enforcement

Mental trace:
- AST: `Column` gained `not_null`, `unique`, `primary_key`, `default`,
  `check`; new `TableConstraints` (table PK, UNIQUE sets, CHECK exprs,
  `ForeignKey`s) stored on `Table`; `CreateTable` now carries them.
  Column flag bits (NOT NULL/UNIQUE/PK) persist in the store's column
  encoding; table-level constraints are session-scoped (Exprs are not
  serialized).
- Parser: `parse_create_table` no longer skips constraint text.
  `parse_column_constraints` handles PRIMARY KEY / NOT NULL / UNIQUE /
  DEFAULT / CHECK / REFERENCES; `parse_table_constraint` handles the
  table-level forms. Bug found while testing: `column_type` never consumed
  textual type names (VARCHAR2/CHAR/...), which the old
  `skip_until_comma_or_paren` used to swallow — now consumed explicitly.
- Executor: `validate_candidate` checks NOT NULL (incl. PK), uniqueness
  (column flags + table PK/UNIQUE sets, NULLs never conflict), CHECK
  (only explicit FALSE rejects), and FK existence (defaulting to the
  parent's PK). `apply_defaults` fills unsupplied columns. Insert builds
  and validates all rows before writing; Update validates each candidate
  against the working copy (skip = self) before write-back; InsertSelect
  and MERGE validate the same way.
- Tests: `m11_constraints_enforced` (dup PK/UNIQUE, NOT NULL, FK, CHECK,
  DEFAULT, UPDATE conflict). 25/25 green.

## M11g — CREATE INDEX: multi-column and UNIQUE

Mental trace:
- AST: `CreateIndex { name, table, cols, unique }` replaces the single-column
  tuple. Parser accepts `CREATE [UNIQUE] INDEX name ON t (a [, b ...])`
  with optional ASC/DESC per column and a `USING BTREE|HASH` trailer.
  `UNIQUE` is consumed by the CREATE dispatch and passed in, so the flag
  is not lost. Executor validates the target table exists (ORA-00942) and
  reports the column list; indexes remain metadata-only (no B-tree).
- Tests: `m11_create_index_multi_column`. 26/26 green.

## M11h — DISTINCT aggregates, STDDEV/VARIANCE, NULLS FIRST/LAST, IS DISTINCT FROM, % / **

Mental trace:
- `Expr::Call` gained `distinct: bool`; parser consumes `DISTINCT` right
  after `(`. `eval_agg` now gathers non-NULL values, dedupes by text when
  DISTINCT, then computes COUNT/SUM/AVG/MIN/MAX; STDDEV/VARIANCE use the
  sample (n-1) divisor and return NULL for fewer than two values.
- ORDER BY keys are now `(key, asc, nulls_first)`; default follows Oracle
  (NULLS LAST for ASC, NULLS FIRST for DESC). The Sort comparator handles
  NULL placement before applying direction, so NULLS FIRST/LAST is
  direction-independent.
- `IS [NOT] DISTINCT FROM` is a new `Expr::DistinctFrom` variant with
  null-safe equality (both NULL -> not distinct).
- Lexer tokenizes `**` before `*` and `%`; `eval_bin` implements power
  (float result) and remainder (NULL on divide-by-zero).
- Tests: `m11_aggregates_nulls_distinct_arith`. 27/27 green.

## M11i — TRUNCATE, CREATE TABLE AS SELECT, ALTER DROP/MODIFY, DROP IF EXISTS

Mental trace:
- `Statement::Truncate`, `CreateTableAs(name, query)`, `DropColumn`,
  `ModifyColumn`; `DropTable` gained an `if_exists` flag (CASCADE
  CONSTRAINTS accepted and ignored — no FK metadata is enforced on drop).
- Parser: CREATE TABLE splits into name + `parse_create_table_rest` so
  `CREATE TABLE t AS SELECT` (or WITH) branches before the column list;
  ALTER handles ADD (existing), DROP COLUMN, and MODIFY with optional
  parentheses; DROP TABLE parses IF EXISTS and CASCADE CONSTRAINTS.
- Executor: CTAS runs `select_rows` and types each new column from the
  first non-NULL value seen (Int/Float/Bool->Int, else Text); TRUNCATE
  clears rows only; DROP COLUMN removes the column and the matching
  element of every row; MODIFY retimes the column definition.
- Tests: `m11_ddl_truncate_ctas_alter_drop`. 28/28 green.

## M11j — parenthesized compounds, compound ORDER BY/LIMIT, NATURAL JOIN, views, SAVEPOINT

Mental trace:
- `parse_select_query` now works on query primaries: `(SELECT ...)` or a
  plain SELECT, chained by set operators. A lone parenthesized SELECT may
  take a trailing ORDER BY/LIMIT; a compound takes compound-level
  ORDER BY/LIMIT applied after set combination (`sort_and_limit_rows`,
  shared by both Compound execution paths). Top-level parse entry also
  accepts a leading `(`.
- NATURAL [LEFT|RIGHT|FULL] [OUTER] JOIN: `build_base` matches on every
  common column name (NULL never matches); outer variants pad unmatched
  sides like their non-NATURAL counterparts.
- Views are session-scoped definitions in `Db.views`. `select_rows`
  materializes any view named in FROM/JOIN positions exactly like derived
  tables (definition order, removed on all exits). CREATE/DROP VIEW parse
  and execute; DROP of a missing view is ORA-04043.
- SAVEPOINT / ROLLBACK TO [SAVEPOINT]: `Store` keeps encoded-Db snapshots
  (oldest first, same-name replaces); rollback restores and drops later
  savepoints, unknown name is ORA-01086.
- Tests: `m11_compounds_views_savepoints_natural`. 29/29 green.

## M11k — quantified comparisons, MEDIAN/LISTAGG, date & string functions, INSERT ... RETURNING

Mental trace:
- Parser: comparison level detects `ANY`/`SOME`/`ALL` after a comparison
  operator followed by `(SELECT ...)` and builds `Expr::Quantified`.
  `EXTRACT(part FROM expr)` is special-cased in `atom` (the part name is a
  literal tag, not an expression) and lowered to a two-argument `EXTRACT`
  call. `INSERT ... VALUES ... RETURNING` parses the returning expressions
  and skips the `INTO` targets.
- Executor: `resolve_subqueries` materializes a quantified subquery's first
  column into `Expr::QuantifiedValues`; `eval` applies three-valued logic
  (ANY decided by one TRUE, ALL by one FALSE, UNKNOWN only when no decisive
  comparison exists; empty set: ALL true, ANY false).
- Aggregates: `MEDIAN` sorts the numeric values (mean of the two middles
  for even counts); `LISTAGG` joins values in row order with the delimiter
  argument. Both joined `is_agg`.
- Scalar: `TRANSLATE` maps characters positionally (past the end of the
  target string deletes), `ADD_MONTHS` clamps the day to the target month's
  length, `MONTHS_BETWEEN` returns whole months when the day-of-month
  matches and otherwise uses Oracle's 31-day partial-month approximation,
  `EXTRACT` reads year/month/day/hour/minute/second from the text date form,
  `USER` is `SYS` and `UID` is `0`.
- `insert_values` helper extracted from the `Insert` arm (validate all rows
  before writing any) and reused by `InsertReturning`, which evaluates the
  returning expressions against each inserted row.
- Tests: `m11_quantified_functions_returning`. 30/30 green.

## M11l — sequences, REGEXP_*, standalone VALUES, N'' literals, privileged no-ops

Mental trace:
- Lexer: `N'...'` national-character literal lexed as a plain string (no
  NCHAR storage class in this engine).
- Parser: `CREATE SEQUENCE` (START WITH / INCREMENT BY honoured, other
  options consumed and ignored), `VALUES` as a top-level query, GRANT /
  REVOKE / COMMENT / `SET TRANSACTION` parsed to NoOp with a success message.
  Dotted `seq.NEXTVAL` / `seq.CURRVAL` are emitted as calls, not columns.
- Executor: sequences live in a thread-local registry (eval has no store
  access); NEXTVAL advances and records the last value, CURRVAL reads it.
  REGEXP_LIKE / REGEXP_SUBSTR / REGEXP_REPLACE / REGEXP_COUNT use the
  `regex` crate; REGEXP_REPLACE replaces all matches (Oracle default).
  Standalone VALUES evaluates each row expression and formats like a
  one-shot query result.
- Tests: `m11_sequences_regexp_values_national`. 31/31 green.

## M12 — PL/SQL anonymous blocks, procedures/functions, cursors, exceptions

Mental trace:
- Lexer: `:=` and `..` are single `Tok::Op` values (previously `:=`
  tokenized as `:` + `=` and `1..3` was swallowed as one number); number
  scanning now stops before a `.` not followed by a digit.
- AST: `Statement::PlBlock`, `CreateRoutine`, `CallRoutine`, and
  `DropRoutine`; PL/SQL AST types (`PlBlock`, `PlStmt`, `PlDeclaration`,
  `PlRoutine`, `PlParam`, `PlHandler`) live in the new `src/sql/plsql.rs`.
  `Db.routines` holds routines session-scoped, exactly like views, and is
  not persisted.
- Parser: `parse_stmt` dispatches `DECLARE`/`BEGIN` to
  `plsql::parse_pl_block_statement`, `CALL` to a top-level call, and
  `CREATE [OR REPLACE] PROCEDURE|FUNCTION` / `DROP PROCEDURE|FUNCTION`
  to `plsql::parse_create_routine`. PL/SQL parsing drives the shared
  `Parser` (`condition`, `parse_select_with_into`, `parse_stmt` for
  embedded DML) so expressions and queries reuse the SQL grammar; the
  parser carries an `in_plsql` flag so user-function calls parse without
  ORA-00904, and a thread-local routine-name registry lets later
  top-level parses accept already-created function names.
  `parse_select` was refactored into `parse_select_with_into` so
  `SELECT ... INTO` can capture targets between the select list and
  `FROM`; `name%ATTR` in `atom` becomes a `PL_ATTRIBUTE` call.
  `additive` now also handles `||` (eval already supported it; the
  parser previously dropped everything after a concat operand).
  `parse()` tolerates one trailing `;`.
- Interpreter (`plsql.rs`): `PlExecutor` walks `PlBlock` with a
  scope-chain environment (frames, shadowing, CONSTANT checks).
  Embedded DML is variable-substituted and run through the normal
  `exec_stmt`; `SELECT INTO` and cursor `OPEN` run through
  `mlir::select_rows` (0 rows -> `NO_DATA_FOUND`, >1 -> `TOO_MANY_ROWS`).
  Expressions are evaluated by `eval_pl`, which resolves variables,
  detects division by zero, dispatches user functions, and otherwise
  pre-evaluates arguments to literals and reuses `eval_call`, so scalar
  functions need no second implementation. Handlers match by name
  or `OTHERS`; unhandled exceptions surface as ORA-01403 / ORA-01422 /
  ORA-01476 / ORA-06502 / ORA-06510 strings. `SQL%ROWCOUNT` /
  `SQL%FOUND` track the last DML row count; cursor attributes track
  open state, found, and rowcount. `DBMS_OUTPUT.PUT_LINE` lines are
  collected and returned as the statement result; an empty output
  yields the Oracle success message.
- Routines: parameters bind `IN` (evaluated), `OUT` (NULL, written
  back to a bare caller variable), and `IN OUT` (both); functions
  return through `PlFlow::Return`. Call depth and loop iterations
  are capped to keep a runaway block from hanging the engine.
- Tests: `m12_anonymous_block_variables_and_output`,
  `m12_procedure_and_function`, `m12_cursor_fetch_loop`,
  `m12_sql_rowcount_and_nested_blocks`. 35/35 green.

## M13 — expression MLIR (SQL + PL/SQL share one lowered form)

Mental trace:
- New `src/mlir/expr.rs`: `Expr` lowers post-order into a flat SSA-style
  instruction list (`Instr`: Const/Col/Bin/Un/Call/In/Like/Between/
  IsNull/DistinctFrom/Case/Cast/Bind/QuantifiedValues/Opaque). Subqueries,
  EXISTS, unresolved quantified comparisons and window functions lower to
  `Opaque` (evaluates to NULL), exactly as the old tree walker did — the
  executor resolves them before row evaluation.
- `sql::eval` now lowers + interprets; the interpreter reproduces the old
  semantics (three-valued IN, BETWEEN, CASE, QuantifiedValues, ROWNUM).
  Call arguments are passed to `eval_call` as evaluated literals, except
  NEXTVAL/CURRVAL, which need the sequence name as a column reference.
- PL/SQL already evaluated expressions through `sql::eval`, so blocks now
  execute the same lowered form with no PL/SQL changes.
- Tests: full suite 35/35 green (no new tests needed — behaviour preserved;
  JIT tests land with M14).

## M14 — x86-64 machine-code generation for numeric/boolean expressions

Mental trace:
- `src/codegen.rs` compiles codegen-able expressions (int/float literals,
  column refs, arithmetic, comparisons, AND/OR/NOT, ABS/SQRT/FLOOR/CEIL/
  ROUND/POWER/MOD) to native x86-64 via a stack-based emitter: subexpressions
  leave their result in xmm0, operands are pushed/popped on the machine
  stack, doubles are loaded through an imm64 bit pattern in rax, and libm
  functions are called by absolute address with 16-byte stack alignment
  tracked by push depth. Code is mmap'd RW, written, flipped to RX, and
  cached per expression; mappings live for the process lifetime.
- `sql::eval` tries `eval_jit` first and falls back to the MLIR interpreter
  for non-numeric expressions, unresolvable variables, or non-finite
  results (e.g. division by zero keeps Oracle's NULL semantics; integer
  division stays with the interpreter).
- Debugging notes: `movq xmm, rax` is 0F 6E (not 7E, which stores), and
  `xorpd`'s ModRM reg field is the destination — both caught by disassembling
  the emitted bytes with objdump.
- Tests: `m14_jit_numeric_expressions`. 36/36 green.

## M15 — PL/SQL statement MLIR + x86-64 codegen for numeric blocks

Mental trace:
- New `src/plsql_mir.rs`: lowers a `PlBlock` into basic blocks of
  `Init`/`Assign`/`PutLine`/`Jump`/`JumpIfFalse`/`ExitLoop`/
  `IterationGuard`/`ForInit`/`ForStep` (expressions stay AST `Expr`,
  reusing `codegen::codegen_type` for eligibility). Declarations must
  be numeric-typed variables with codegen-able defaults; every column
  reference must resolve to an in-scope declaration or FOR variable;
  boolean-typed values are rejected in value positions (a stored
  1.0/0.0 would print as a number). `EXIT` lowers to `ExitLoop` and a
  fixup pass rewrites it to `Jump` of the innermost loop end. FOR
  bounds are evaluated once into hidden `__FOR_LOW_n`/`__FOR_HIGH_n`
  slots; the header tests the loop variable against the bound slot.
  Anything else — SQL, SELECT INTO, calls, cursors, handlers,
  RETURN/RAISE, nested blocks, non-numeric variables — returns None.
- New `src/plsql_codegen.rs`: emits a function taking a mutable f64
  frame (MIR order), a PUT_LINE callback and a context pointer, held
  in callee-saved rbx/r12/r13 so libm calls cannot clobber them.
  NaN is the NULL sentinel (propagates through arithmetic, falsy in
  conditions via the JumpIfFalse comisd/jp test; comparisons with a
  NaN operand yield 0.0). A zero divisor jumps to an abort path
  returning 1, and each loop header counts iterations against
  MAX_LOOP_ITERATIONS — an abort discards output and the block is
  re-run through the interpreter. PUT_LINE formats integral values
  as integers and others with `{:.15}` like `Value::Float::to_text`.
  Blocks are cached by `{:?}` of the `PlBlock`; mappings leak for
  the process lifetime, as in `codegen.rs`.
- `execute_pl_block` tries `try_execute_compiled` first and falls
  back to `PlExecutor` on any non-compilable block or runtime abort;
  compiled blocks touch no store state, so the fallback is exact.
  `codegen::codegen_type`/`NumType` became `pub(crate)` for reuse.
- Debugging notes: `mov r/m64, r64` (89) takes the source in the reg
  field — `mov rdi, r13` is `4C 89 EF`, not `E8`; `cvttsd2si` is
  `F2 48 0F 2C /r` (the `0F` matters). Both caught by disassembling
  the emitted bytes with objdump.
- Tests: `m15_while_loop_sums_and_put_line`,
  `m15_if_elsif_else_selection`, `m15_for_reverse_loop`, `m15_exit_when`,
  `m15_mixed_block_falls_back` (numeric loop + SELECT INTO runs the
  interpreter). 41/41 green.

## M16 — PL/SQL CASE statement (searched + simple), MLIR + x86-64

- `src/sql/plsql.rs`: new `PlStmt::Case { selector, branches, else_body }`,
  parsed by `parse_case_statement` (no selector when the next token is
  WHEN, else `parser.condition()` as selector). Interpreter arm evaluates
  the selector once for simple CASE and compares with `cmp_val`, never
  matching NULL; searched CASE uses `truthy` per branch, mirroring `If`.
  Both return the chosen body's `PlFlow`, so `EXIT`/`RETURN` propagate.
- `src/plsql_mir.rs`: `lower_case` reuses `lower_if`. Searched CASE
  passes branches through; simple CASE synthesizes `selector = when`
  conditions. `lower_if`'s `check_expr` rejects non-numeric selectors
  or WHEN values, so the whole block falls back to the interpreter.
  No new `MirInstr` — CASE compiles through the existing basic-block
  MIR and `plsql_codegen` x86-64 emission.
- Latent M15 bug fixed (found by `m16_case_inside_loop_with_exit_when`,
  which hung): `lower_if` assumed the true block was the next block in
  layout order, but loops pre-allocate their end block before lowering
  the body, so a true condition fell through into the loop-end block
  and looped without hitting the iteration guard. `lower_if`, `WHILE`
  and `FOR` now emit an explicit `Jump` to the true/body block, and
  loops finish via `finish_loop_end`: the pre-allocated end block
  becomes a trampoline `Jump` to a fresh continuation block, so
  following statements never fall through into body blocks.
- Tests: 6 `m16_*` (searched middle/ELSE, simple match/ELSE, CASE in
  LOOP with EXIT WHEN, VARCHAR2 fallback). 47/47 green.

## M17a — INSERT ALL/FIRST, UPDATE ... FROM, DELETE ... USING (2026-12-27)

- `src/sql/ast.rs`: `Statement::InsertMulti { first, branches, query }`
  with `InsertMultiBranch { table, cols, when, values }`;
  `Statement::UpdateFrom { table, assigns, from_tables, joins, cond }`;
  `Statement::DeleteUsing { table, from_tables, joins, cond }`.
- `src/sql/parser.rs`: `parse_insert_multi` parses `WHEN cond THEN INTO`
  branches (plus unconditional `INTO` branches) followed by a shared
  `SELECT`/`WITH` query; `parse_from_sources` parses comma and
  `JOIN ... ON/USING` (single- and multi-column USING) source lists for
  UPDATE FROM / DELETE USING, registering aliases. `INSERT` dispatches
  to `parse_insert_multi` on `ALL`/`FIRST`.
- `src/mlir.rs`: `build_base` is now `pub(crate)` so DML can reuse the
  join engine for FROM source rows.
- `src/sql/mod.rs`: `exec_insert_multi` runs the query once, evaluates
  each branch's WHEN and VALUES against the query row, validates via
  `validate_candidate` against the table plus staged rows, and appends
  per table in one write (FIRST breaks after the first matching
  branch). `exec_update_from` updates each target row at most once via
  the first matching FROM combination, with assignments evaluated on
  the combined target+FROM row. `exec_delete_using` drops a target row
  when any combination matches.
- Tests: `m17_insert_all_and_first`, `m17_update_from_and_delete_using`.
  49/49 green.

## M17b — GROUPING SETS / ROLLUP / CUBE, FETCH FIRST PERCENT, SAMPLE (2026-12-27)

- `src/sql/ast.rs`: `Statement::Select` gains `grouping_sets`
  (expanded key lists), `fetch_percent`, and `sample`
  `(percent, seed)`; all construction sites updated.
- `src/sql/parser.rs`: `parse_grouping_construct` expands
  `GROUPING SETS (...)` verbatim, `ROLLUP` into prefix sets, and
  `CUBE` into all subsets (largest first), handling composite
  parenthesized elements. `FETCH FIRST n PERCENT` sets
  `fetch_percent`; `SAMPLE [BLOCK] n [SEED (k)]` / `TABLESAMPLE`
  parse after the first FROM source (`SAMPLE`/`SEED`/`BLOCK` added
  to STOP_KWS so they are not swallowed as aliases). `GROUPING`
  added to KNOWN_FUNCTIONS.
- `src/mlir.rs`: GroupBy op gains `group_sets`; with sets present it
  runs one grouping pass per set and evaluates expressions with
  `eval_group_expr_masked`. Fetch op gains `fetch_percent` (limit
  becomes a rounded percentage of the row count). `select_rows`
  applies deterministic LCG sampling after `build_base`, before
  WHERE, when `sample` is set.
- `src/sql/mod.rs`: `eval_group_expr_masked` / `truthy_group_expr_masked`
  — aggregates fold per group, `GROUPING(x)` is 1 when `x` is
  outside the active set, bare columns outside the set yield NULL.
- Tests: `m17_grouping_sets_rollup_cube`, `m17_fetch_percent_and_sample`.
  51/51 green.

## M17c — CONNECT BY, PIVOT / UNPIVOT (2026-12-27)

- `src/sql/ast.rs`: `Expr::Prior`; `Statement::Select` gains
  `connect_by`, `connect_start`, `connect_nocycle`, `pivot`;
  new `PivotSpec` for PIVOT/UNPIVOT.
- `src/sql/parser.rs`: `PRIOR` prefix in `unary`; CONNECT BY /
  START WITH (either order, optional NOCYCLE) after WHERE;
  `parse_pivot` / `parse_unpivot` after the FROM clause;
  `CONNECT_BY_ROOT`, `PIVOT`, `UNPIVOT`, `INCLUDE`, `EXCLUDE`
  registered so they are not swallowed as aliases.
- `src/sql/mod.rs`: `resolve_prior` substitutes PRIOR subexpressions
  with the parent row's values as literals.
- `src/mlir.rs`: `hierarchical_rows` walks START WITH roots
  depth-first, appending synthetic `LEVEL` and `__ROOT_<col>`
  columns; `CONNECT_BY_ROOT(col)` in the projection is rewritten to
  the synthetic root column. `apply_pivot` groups projected rows by
  the non-pivot columns and aggregates per pivot value; UNPIVOT
  widens each listed column into name/value rows (NULLs dropped
  unless INCLUDE NULLS).
- Tests: `m17_connect_by_hierarchy`, `m17_pivot_unpivot`.
  53/53 green.

## M17d — SYNONYM, TYPE, ALTER TABLE RENAME (2026-12-27)

- `src/store.rs`: `Db` gains `synonyms` (alias -> target) and
  `types` (name -> kind). `table()`/`table_mut()` resolve synonym
  chains (cycle-guarded) and compare case-insensitively, so every
  existing lookup — SELECT, INSERT, UPDATE, DDL — honours synonyms.
- `src/sql/parser.rs`: `CREATE SYNONYM ... FOR ...`, `DROP SYNONYM`,
  `CREATE [OR REPLACE] TYPE ... AS OBJECT|TABLE OF ...` (attribute
  list skipped via `skip_parens`), `ALTER TABLE ... RENAME TO ...`
  and `RENAME [COLUMN] old TO new`.
- `src/sql/mod.rs`: exec arms register/drop synonyms and types in the
  session `Db`, and rename tables/columns in place.
- Tests: `m17_synonym_type_rename`. 54/54 green.

## M17e — NEXT_DAY, LAST_DAY, CONVERT, XMLAGG, CORR, REGR_* (2026-12-27)

- `src/sql/parser.rs`: NEXT_DAY, LAST_DAY, CONVERT, CORR, XMLAGG and
  the REGR_* family added to KNOWN_FUNCTIONS.
- `src/sql/mod.rs`: `NEXT_DAY` (strictly next occurrence, full and
  abbreviated weekday names, via days_from_civil/civil_from_days) and
  `LAST_DAY` (month-end via days_in_month); `CONVERT` returns the
  text unchanged (charset conversion is a documented no-op);
  `eval_regression` computes CORR and REGR_COUNT/AVGX/AVGY/SLOPE/
  INTERCEPT/R2/SXX/SYY/SXY over (y, x) numeric pairs skipping
  NULL/non-numeric rows; `XMLAGG` concatenates non-NULL values
  (XMLType rendering is out of scope for the clone). All regression
  names added to `is_agg`.
- Tests: `m17_date_convert_and_regression_functions`. 55/55 green.

## M17f — LATERAL / TABLE(), MODEL, literal validation, error fallbacks (2026-12-27)

- `src/sql/parser.rs`: `LATERAL (SELECT ...)` and `TABLE (SELECT ...)`
  parse as derived tables (alias required, as for plain derived
  tables); `MODEL ... RULES (measure[dim] = expr)` parses into
  `ModelRule` assignments; DATE/TIMESTAMP literals are format-checked
  at parse time (ORA-01847 on malformed shapes); unknown CREATE /
  DROP / ALTER / SET statements now return `Statement::Error`
  (ORA-00900) instead of degrading to `Statement::Empty`.
- `src/mlir.rs`: MODEL rules apply row-wise to the projected result
  in rule order (documented limitation: no cell-reference RHS).
- `oracle-rust-sql-gaps.md`: audited and updated — every verified-missing
  gap is now implemented/tested; remaining limitations are stated
  inline (MODEL row-wise, CONVERT charset no-op, XMLAGG
  concatenation, ISO-text dates).
- Tests: `m17_lateral_model_and_date_validation`. 56/56 green.
  Benchmarks re-verified: TPC-H (Q1/Q5/Q6/Q12/Q22) all ok;
  TPC-C 600/600 succeeded.

## Rename: ooo-* -> subject-* (2026-12-27, commit `aac8439`) — SUPERSEDED

- Per Larry's instruction, the `ooo` prefix was replaced by `subject`
  throughout the tracked tree: `git mv` for `ooo-exp`, `ooo-plan`,
  `ooo-req`, `ooo-review`, `ooo-sql-gaps`, `ooo-plsql-gaps`, and
  `history-ooo`; all cross-references updated in `AGENTS.md` (rule 10
  then pointed at `subject-review.md` / `subject-issues.md`), `README.md`,
  `docs/DESIGN.md`, `src/net.rs`, `src/ttc.rs`, and the doc headers.
- Desk-check: `grep -rn ooo` over tracked sources returned nothing;
  `graphify-out/` (generated) and `work/` (scratch) intentionally
  untouched. No code logic changed (comment-only in `src/`), so the
  56/56 test suite was unaffected.
- Correction (same day): `subject` was still a placeholder. In the
  parent template `ooo` / `<subject>` stands for the actual project
  subject; for this repo that is `oracle-rust` (directory and Cargo
  package name). See the next entry.

## Rename: subject-* -> oracle-rust-* (2026-12-27)

- `git mv` for `subject-exp`, `subject-plan`, `subject-req`,
  `subject-review`, `subject-sql-gaps`, `subject-plsql-gaps`, and
  `history-subject`; every `subject-` / `history-subject` reference
  rewritten to `oracle-rust-` / `history-oracle-rust` in `AGENTS.md`
  (rule 10 now also states `<subject>` = `oracle-rust`, never the
  literal words `subject` or `ooo`), `README.md`, `docs/DESIGN.md`,
  `src/net.rs`, `src/ttc.rs`, `history-oracle-rust.md`, and the doc
  headers. The bare word `subject` in the UNPIVOT test column alias
  in `src/sql/mod.rs` is a SQL identifier, not a filename, and was
  left untouched.
- Desk-check: `git grep 'subject-'` and `git grep 'ooo'` over tracked
  sources return nothing (outside this ledger's historical entries);
  `graphify-out/` (generated) and `work/` (scratch) untouched.
  Comment/doc-only change — no code logic touched, 56/56 suite
  unaffected.

## Docs refresh: req / plan / issues / CTO handoff (2026-12-27)

- Desk-check before writing: req still said "verify sha256 on next
  pass" (confirmed in `oracle-rust-exp.md`) and "greeting emit"
  (superseded by M9 client-first framing); plan stopped at M10 while
  M11a–M17f and both benchmark runs were already committed. Both
  rewritten against `git log`, the gaps audits, and the bench
  results files.
- Verified against source before stating: `sqlparser` is used only
  by one `mlir.rs` test; `SET TRANSACTION` is a `NoOp` success;
  `eval_call`'s default arm still returns `Value::Null` (issue I8);
  DECODE/NULLIF/NVL2/FLOOR/CEIL/LPAD/RPAD/INSTR/REPLACE/
  GREATEST/LEAST/CHR/TO_CHAR/TO_DATE/TO_NUMBER/POWER/SQRT/ASCII/
  INITCAP/REGEXP_* are present (the §5 "missing" list in the SQL
  gaps audit is stale — flagged, not rewritten here).
- New `oracle-rust-issues.md` (first creation; rule 10 pointed at
  it since M2 but it never existed): 9 open issues with
  reproduce/root cause/solution/resolved + milestone, plus a
  resolved-issues table. `oracle-rust-handoff.md` written for the
  CTO with benchmark caveats stated inline.
- Docs-only change: no code touched, 56/56 suite unaffected.

## M24 — pre-commit trace
Traced CLI options → configure → Store/Server construction → seed and inherited connection worker. Verified kernel masks are derived from allowed IDs, syscall lengths in bits versus bytes and rollback of CPU affinity on a failed bind. Traced exec_stmt DDL/DML and PL/SQL callers through finish_statement, table_mut and explicit snapshots. File-backed decoding wraps each table once. No volatile call reaches a codec or filesystem. Checked conflict and invalid-node errors, table aliasing and unchanged-table identity. Existing file format limitations and client-first handshake remain. No new unsafe row access.

## M24 post-commit 844b762
Reindexed 21 src files, traced configure and all nine finish_statement callers through save, and manually checked the two src/bin callers excluded by the indexer. Read SQL and PL/SQL call sites and Store snapshot/codec paths. No new placement or snapshot defect reproduced. Follow-up M25 targets pre-existing join correctness problems and statement copies.

## M25a pre-commit
Traced parser table_ref and both USING paths through build_base, exec_update_from, exec_delete_using, select_rows and execute_ops. Probe positions come from enumerated right rows. Index construction checks key bounds before access, NULLs do not match, and mixed types fall back. Qualified ON retains its full expression. Moved Seed inputs avoid a second copy and preserve empty relations. No new unsafe code.

## M25a post-commit 04570e8
Reindexed src and checked callers select_rows, exec_delete_using and exec_update_from. Traced equality selection through the index and comparison fallback. Empty input and malformed keys do not produce out-of-bounds indices. The ordered bucket traversal preserves left order for UPDATE FROM. No further defect reproduced.

## M25b pre-commit
Checked exec_stmt callers, PL/SQL substitution and select_rows → execute_ops. Only a standalone ungrouped COUNT(*) without HAVING or DISTINCT is reduced directly. Filtered rows keep pre-filter indices. Group buckets store vector positions so hashing cannot reorder groups. Revalidated prepared frame clearing after interpreter fallback and the variable count before native calls. Read all validation callers. Existing row iterators see earlier staged candidates and stale row references end before publication. The SQL JIT still retains one executable mapping per predicate variant. Reproduction and fix plan in M26.

## M25b post-commit 5949d6c
The graph confirmed six validation callers plus Prepared::new → lookup_compiled → compile. Rechecked shared row staging, deletes, group and count pipeline guards. No new buffer or statement consistency defect reproduced. Confirmed pre-existing executable memory retention in both code generators, with separate 4,096-statement SQL and PL/SQL regressions. M26 addresses both.

## M26 pre-commit
Traced SQL Prepared::new and PL/SQL try_execute_compiled through their independent LazyLock caches to Code::publish. Checked nonempty code, checked rounding to the OS page size, copy length and RW-to-RX transition. Failed mprotect drops the mapping. Entry points stay paired with their generator-specific ABI and are only called while an Arc and full frame remain alive. FIFO removal reduces cached mapping bytes. Active or oversized mappings can live outside this bound until the call ends. The two real-process tests measure anonymous executable mappings independently. The eviction test also executes a retained compiled expression and checks release of its final owner.

## M26 post-commit 2f48ffe
Reindexed src, traced get_or_compile → publish and manually followed the two MutexGuard call sites that the index did not resolve. Verified that the SQL and PL/SQL static caches are independent, publication moves the correct variable vector with the code, and active calls hold an owning Arc through return. Both independent 16 MiB reproductions now stabilize at 4 MiB. No outstanding issue in the tested eviction paths.

## M27 Docker checks
Reviewed the two shell entry points, topology validation, staging, readiness barrier, masks and timeout path. No Docker socket mounted inside a container. No privileged mode or host settings changed. Only SQL values and readiness markers are exchanged. Resolved guest loader issue in the experience log.

## M28 pre-commit
Followed main → HA member/connector → kernel member and writer locks → initial reconciliation → Unix listener → per-client Session → Parser and exec_stmt → private Store → foreign-key checks → version comparison → publication → client reply. Locks outlive all active worker threads. Commands are bounded and an incomplete line is discarded. A lost connection drops its transaction. Readers can retain an earlier snapshot through disk sync. The next writer sees the new version before taking a commit decision. A stale writer aborts. Errors after attempting to publish stop the process so a replacement always consults CURRENT. Standby reload is guarded against concurrent slot reuse. Each table descriptor includes its write generation to avoid stale equality after skipped updates. The two-slot schema keeps the previously committed version intact until rename. Only dedicated private local directories and trusted clients are supported. Checked existing candidate validation on INSERT, multi-insert, MERGE, UPDATE and UPDATE FROM. Reviewed new AST serialization and thread-local registry restoration. No new unsafe code.

## M28 post-commit e37a137
Reindexed 28 Rust files. Traced the main.run → serve path, session execute, refresh and Storage.publish via codebase-memory-mcp. Confirmed both publish callers, startup and Engine.commit, hold the publication file lock. Verified a client thread holds a strong engine reference for the lifetime of a request, including the writer lock, and cold refresh uses the same checksum rules on both members. Manually checked the FIFO interruption test and process ownership on failures. No new defect on exercised paths.

## M29 harness review
Traced the shared setup from both scripts. Each argument must name a distinct sysfs memory node with local CPUs. Both probes mount the same staged executable and libraries read-only. Only the HA test shares a writable private directory. The test records IDs from its own Docker launches, compares effective process masks and exact ordered rows, checks the standby generation again after rejoin, kills only those IDs, requires exit 137 and cleans up by ID. The held SQL session uses a bounded timeout. No image pulls, daemon configuration changes or access to production containers.

## M30 pre-commit resident execution
- Traced execute_ops, select_rows and the direct DML callers of build_base. Only SELECT with explicitly known outputs narrows USING inputs. NATURAL, general ON, wildcard and opaque expressions keep the original columns. Resolution preserves original owner and column order. Early predicates require an inner chain, supported side-effect-free comparisons, no SAMPLE and no ROWNUM reference. Missing owners defer to the final WHERE. Outer joins still emit NULLs using the projected widths.
- Traced resident scan → candidate positions → bound predicate → projection or group → sort and fetch. Positions always refer to the original table, preserving scan ROWNUM. Programs bind once per operator, with immutable schema, checked slot reads, and initialized native frames. The sequence-name path avoids rewriting named arguments. Interpreter scratch retains capacity only during a statement. Hashed constant lists retain NULL and recheck numeric collisions. Scalars using sequences, HAVING, grouping sets and window inputs retain general evaluation. Streamed aggregate state and materialized evaluation share the same accumulator and typed empty-group behavior. Integer sums use a widened accumulator to avoid intermediate overflow.
- Traced candidate selection through UPDATE validation, append, replacement, direct mutation, DDL, rollback, snapshot change and HA commit. Weak handles never keep a table alive. Only validated changes advance a handle. Appended mixed keys and changed keys discard affected indexes. Other changes break identity automatically through Arc::make_mut. All hits still run the predicate and constraints. The per-session cache contains up to eight indexes and no serialized state. One index can still have one row position per input row. Transaction-level copy-on-write and full changed-table durability costs remain.
- The integration-only System allocator counts requested bytes with relaxed atomics. All layouts and pointers are forwarded directly to the system implementation. No hooks in the production executable. The release comparison uses uninstrumented binaries.

## M30 post-commit 383fc65
Reindexed Rust sources and traced Store::candidates and replace_rows, execute_ops, resident::scan and build_projected_base. Rechecked SELECT, standalone and PL/SQL DML, cursor and SELECT INTO callers. Confirmed the full predicate runs on indexed candidates and the join extraction excludes unresolved or opaque operations. Rechecked sequence calls, frame reuse, empty groups, result ordering, committed version changes and scheduler-independent allocation tests. No new defect found on these paths. Large concurrent sessions can use additional index memory as documented in README.md.

## M31 single-member recovery
Traced single-argument selection through docker-setup.sh, launch, primary, verify_masks and kill_member. The server is PID 1 with its own ext4-backed host directory. Only the captured ID is killed, restarted and removed. The writer FIFO stays open through the crash. The client's private rows and a second session's committed rows are compared before SIGKILL. On recovery both exact rows and the generation must match. A second cycle checks a write committed after recovery. The single-member branch exits before launching a standby. The existing two-member path is unchanged when given two arguments.

## M33
Traced execute_pl_block through numeric MIR or native block publication, generated calls, typed expressions, cursor cleanup and handler exits. Each machine call borrows the frame synchronously. Immutable boxed operands and RX storage have the same owner, branch offsets are checked and the code-cache locks are released before entry. Expression branches preserve one output and discard temporary state on errors. SQL aggregates bind the group and evaluate their arguments through prepared native expressions. No opcode loop remains. The SQL pipeline still dispatches OpKind until M34.

## M34
Traced run_sql_with and HA Transaction::apply to exec_stmt, generated family sites, the query pipeline, predicate and compound emitters and staged mutation helpers. Frame lifetimes keep the store, row set, indices and bound values alive for the entire native call. Scan fusion consumes stages only from the same batch. Helper errors jump past back edges. No partial DELETE is applied on a predicate error. Rechecked zero limits, projection slots, typed column loads, duplicate rows and mutation validation. The SQL transaction manager still controls publication and recovery. On Linux x86-64 the release process maps anonymous RX pages. Disassembly shows real back edges at offsets 0xdb to 0x46 in the mixed block and 0x73 to 0x04 in UPDATE. Compilation currently repeats for changing numeric literals.

## M35
Traced Prepared::new, codegen_type, lookup_compiled, load_var, call_libm and Prepared::run. Metadata for the same code includes ordered variable names. The cache key covers both the instruction bytes and that metadata. Column slots are overwritten before each native call. Constant slots are private and retained. rdi is saved on the stack before invoking libm and restored on both odd and even operand depths. Argument loads use displacements within the constructed frame. Rechecked the original eviction coverage with varying variable names because changing only a value no longer changes the kernel.

## M36
The comparison driver checks unique source anchors, builds into a fresh directory and runs one bounded child at a time. It rejects mismatched data, query failures and missing outputs. The SQLite callback borrows both C arrays only during the synchronous call and copies all data. Numeric tolerance is appropriate to the seeded floating-point amounts. Fixed-width text fields are compared using the generated delimited format. The comparison is limited to the supplied deterministic workloads.

## M37
Reviewed export → private driver → trace → canonical cells and replay → run_sql_with / exec_stmt → byte comparison. Anchors must be unique. The driver validates row counts and successful operations. Scale and delimiter checks are specific to this fixture. Every timed SQL output is retained until verification. Optional SQLite instrumentation keeps the same unique-anchor guard.

## M38
Checked load → shape and key checks → schedule → five phases → result comparison. Each NewOrder waits only on earlier producers using release/acquire. Each later writer owns its district, except the protected warehouse sum. Scans test immutable keys before reading mutable carrier cells. The fixed five-line grouping is validated during load. Append slots, per-request read capacities, integer bounds and queue sizes cover the fixed fixture. Input text remains owned for the lifetime of the process. This is a local benchmark with trusted generated files, no network input.

## M39a
Traced exec_stmt → execute_select → select_rows → direct::scan → emitter → prepared numeric or typed predicate → slot projection → format_result. Only single-source numeric-lowerable conditions qualify. No subqueries, side effects or ambiguous join owners. COUNT(*) has a dedicated site and emits one row on zero hits. The unrolled column calls have bounds-checked loads with NULL for missing cells. The local frame owns the per-call slots and retains the source while the code runs. Width is checked before selecting one of 17 cache entries. Publication and leaf errors are surfaced without replay. Complex shapes continue through the general native pipeline.

## M39b
Verified profile generation, per-process output names, atomic training counters, llvm-profdata merge, Clang optimizer and LLVM plugin log. Timed executable excludes instrumentation. The same negative controls and ASan/UBSan runs passed.

## M39c
Checked the binding whitelist, disjoint source grouping, bounded scoped thread creation, executable lifetimes and ordered output slots. Workers compile one native chain each and invoke existing native statement sites. Shared Arcs are immutable. Writes target private table versions. All workers finish before any table is exposed and the outer transaction can still roll back. A batch is a closed SQL stream. Applications with results feeding later requests must form separate batches. Unproven dependencies fail before launch.

## M39d
Moved the one-statement projection and update binders into shared Plan and Update code. Read slots are valid for the lifetime of the exclusive store borrow. No DDL is allowed between binding and use. Emission appends one binding per specialized call. The generated call removes exactly one binding from its typed queue. Control exits immediately on any error. Index lookup and mutation validation still use the current table at execution time. Checked paths through select_rows, mutation::update, Worker::compile, Worker::run, native leaf errors and result assembly.

## M39e
Traced exclusive Store borrow → scoped table partitions → native statement writes → partition Drop. Every table appears in one queue. No query can observe an empty placeholder. Table handles return after scoped threads have exited, including on worker failure. UPDATE saves each displaced row in order and rollback replays the log backwards before removing appends. The guard supports read, append and replacement only. DDL, table deletion and cross-table operations are excluded by the dependency proof. A live external Arc or savepoint still forces the original copy-on-write isolation. Table identity checks prevent a stale lookup from matching a mutated version.

## M40a
Traced startup option validation, source lock acquisition, typed snapshot decoding, two-copy publication, cold readback, atomic no-replace rename and parent directory sync. Source acquisition opens an existing lock read-only and never creates a source directory. File drop releases the shared publication lock. Destination staging is private and outside the source. No cleanup targets a pre-existing directory. A failed parent sync after rename requires checking the new path. File permissions, checksums and locks assume trusted local storage. Checksums detect accidental corruption. They do not authenticate a backup supplied by an untrusted party.

## M39f
Reviewed parse_batch, worker limits, chunk sizing, Worker::compile and Batch::execute. The parser uses independent token buffers and non-overlapping result slices. Statement position is preserved for uneven chunk sizes. A worker-limit or syntax error is reported before execution. A single scoped helper now drives all three stages. The caller runs the first lane. Any spawned threads are joined before returning a normal error. A worker spawn failure cannot publish a partial batch. The locality check is still authoritative for supported statements. Thread-local routine calls are outside this API.

## M40b
Traced --connect and --batch-workers into length-bounded reads and replies, Session::batch, Batch::prepare / execute, Session::complete, Transaction::finish and Engine::commit. A truncated body fails before parse and closes the connection. An explicit session keeps successful changes private, discards them on disconnect and enters the existing aborted state after a SQL error. Read-only plans cannot run volatile expressions. An implicit batch publishes one full generation after conflict checks. The caller must reconcile a lost response. Checked the standalone kill harness uses only its own child PID and private workspace.

## M39g
Inspected direct::Plan binding, the numeric slot ABI, equality candidate buckets and version changes on append, replacement, rollback and new snapshots. The SIMD path accepts exactly a numeric key equality and one numeric range, both with literal right operands and resolved columns. A NULL or mixed quantity returns to the scalar JIT. Each index holds at most one 1 MiB numeric projection. Writes discard the projection even if an index on an unchanged key survives. The operation and tail pick a static RX mapping. The even prefix is nonempty and the tail uses one MOVSD. Only caller-saved registers are modified. The emitted short branch targets the first packed load. Both loop lengths and all four predicates have differential tests.

## M39h
Rechecked projection slots, the native bound filter, resolve_order, the general pipeline and the direct emitter. A distinct site per width and ordering mode keeps unsorted loops free of finalization calls. End of scan jumps to the ordered stage. Errors bypass it. An invalid key returns to the ordinary resolver for its SQL diagnostic. NULL ordering remains independent of direction. Only finite numeric and NULL sort keys qualify for linear selection with the first equal row retained. Other keys use the same stable comparator as the general stage. Aggregates, WITH TIES, offsets, percent and other limits remain on the general pipeline. An empty result does not index a missing row. Checked that the added parameters live for the complete native call and the worker owns the predicate.

## M40c
Reviewed startup through Limits::load, local listener, reserve, session teardown and Session::batch. Only the owning primary accepts sessions. Invalid environment values fail before opening locks. Each accepted stream either receives a nonblocking best-effort refusal, or owns a reservation through handle, including on thread creation failure and unwind. The session is dropped before the reservation, then the stream is closed. A failed blocking socket read discards the transaction. Read and write timeouts do not bound elapsed query time. Atomic subtraction cannot wrap. A non-cloneable guard returns each reservation once. Worker validation precedes subtraction of the calling lane. Parsing and execution join all scoped workers before returning. Failed admission in a transaction passes through the same aborted-transaction path as other SQL errors. A socket failure during a commit response still has an ambiguous outcome.

## M39i
Traced Worker::compile through Plan::bind_with and Update::bind into Templates::bind. Each cache is scoped to one immutable input schema. The key includes unary and binary arity, exact operator and column names, operand order and literal discriminants. Calls and unresolved expression shapes retain ordinary preparation. The bounded prefix key has no execution role. Both emitters visit the supported leaves left-to-right. Check argument counts before rewriting the numeric frame and before creating typed input slots. Each invocation owns its scratch and values. The code and typed IR survive cache drop by Arc and the latter publishes one typed executable per template on demand. No runtime AST evaluation was added. The separate local path retains PRIOR and window binding. Reviewed both seeded exports, checked the u64 conversion precedes driver source output and retained the baseline exact count checks.

## M39j
Traced CLI, session, batch and PL/SQL entry through Lexer::tokens and Parser::parse. A lexical failure discards the entire prefix, including otherwise valid DML before a bad trailing comment. The standard error path aborts the current transaction. Decimal and exponent scanning consumes at least one digit and never consumes a range operator. UTF-8 slices begin and end at ASCII delimiters or numeric boundaries, and quoted delimiters are doubled explicitly. Input length bounds all byte advances and missing delimiters are checked before slicing. Reviewed statement, transaction and batch verification. Out-of-range integer literals are rejected at tokenization before unary operators. Existing SQL numeric precision limits remain.

## M39k
Traced both cfg builds from replay through authoritative snapshot checks, parse, binding, joined worker execution and drop. Markers are external to the wall and allocator samples. All allocator methods forward the original layout, growth size and pointer and use no recursive allocations. getrusage reads initialized storage only after success. Checked the missing marker case and both reports. No engine or ordinary replay instrumentation is enabled by default.

## M39l
Reviewed execute_select, exec_stmt and Worker::compile through format_result.
An empty result returns after its count. Empty headers and ragged rows still
emit their own newline. All writes use safe String growth. The initial
estimate saturates and is capped before addition. Value::to_text takes a
direct text clone or invokes Display, which calls write_text on primitive
fields only. No recursive Display call. The f64 conversion compares exact
round-trip bits below the consecutive integer bound and leaves negative
zero to the existing standard formatter. Formatting has no dependency on
thread-local state. No changes to native compilation or publication.

## M39m
Reviewed INSERT, UPDATE, MERGE, multi-insert and UPDATE FROM calls to
candidate validation. Key discovery preserves column, primary and composite
ordering. Missing columns decline a whole key set as before. Staged updates
always validate changed keys against the staged view, exclude the current
row and still enforce NOT NULL, CHECK and FK. In the unchanged singleton
case, finite numeric buckets are distinct and nonempty when their count
equals row count. Equal numeric values cannot hash to separate buckets.
Negative zero is normalized. Rounding can only introduce false collisions.
An invalid or stale proof falls back to the full comparison.
Lookup construction never changes table storage. Version handles are weak,
so mutable access disconnects obsolete indexes. Payload replacement reuses
only valid indexes. Rollback cannot use a proof from another version.
No unsafe code was added. A cold proof may build an index even when the
residual filter later rejects all candidates. This is a memory and startup
tradeoff within the existing bounded index count.

## M39n
Traced Worker::compile through Plan::bind_with, Templates::bind and
Filter::bind_with. The binder borrows comparison names only during binding.
Generated closures capture resolved offsets, flags and functions. Each
site owns its argument vector. Full shape equality includes list ranges,
operand positions, column identities and all negations. Partial filters
omit both arguments and terms for absent columns. Each retained slot was
populated before the corresponding instruction was emitted. Terms retain
no pointers to argument storage. Bound code remains alive via Arc after
the cache is dropped. Oversized shapes use the same native compiler
without retention. Checked typed NULL/text kernels and numeric exits,
including expression trees with repeated literals. No new unsafe code.
The ordinary scan, partial join and batch use the same filter emitter.

## M40e
Traced export through the original driver's transaction return, statement
bytes and independent replay export. SQL and reply byte offsets include
one final newline, with the existing socket client writing the last request
newline itself. Checked strict UTF-8 ranges and complete coverage. The
five scheduled phases use the same dependency keys as the C reference.
Only earlier indices can block a NewOrder. Waits have deadlines, and
only explicit serialization aborts retry. Each response is compared
to the frozen statement replies, including affected-row counts. Recovery
requires the expected generation and all nine tables on promotion and cold
restart. The initial comparison allows independent append order and less
than 1e-7 absolute rounding drift in the single final warehouse total.
Post-kill comparisons require the exact prior bytes, including row order.
The test uses real engine processes in disposable directories only.

### M39p prepared execution

Traced parse_batch through both entries into Worker::compile. Strict
compilation accepts only bound reads, updates and literal inserts. Binding
can drop a partial worker without executing any statement. The exclusive
store borrow preserves schema slots. Probe retains only the column and key.
The current table version is selected for each execution. Check both
conjunction branches before using an index. Numeric and typed programs
retain private arguments. Packed count compiles both tails without reading
a row. A missing SIMD site uses the prepared scalar loop.

Traced regular and prepared INSERT through Frame. Both use positions
0..rows.len(). A regular insert builds one row before validation. A
prepared insert already owns the full buffer. Uniqueness sees only the
validated prefix and live rows. Failure drops the frame before publication.
Successful publication uses the same append, finish and reply functions.
RETURNING still borrows the final inserted slice. Checked cross-worker
abort, duplicate keys, NULL, missing columns and caller rollback. No new
unsafe code or serialized data format. The benchmark checks all replies
and the final database outside the clock. C keeps the old inner interval
and measures the outer interval with the same monotonic clock.

### M39q borrowed index positions

Traced the bound equality descriptor through direct reads, pipeline scans
and UPDATE. The version token is the same Arc as the table being read.
Missing keys return an empty slice and unsupported value domains require
a full scan. The borrowed slice cannot escape the native invocation.
Each key proof finishes before the final probe. A constrained update can
probe twice to preserve the existing cheap no-match behavior. Unsupported
mixed keys can incur a second failed index build. All other validation
still examines live rows and staged changes. Validation only consults the
database for references. Insert, update and delete frames share that
immutable reference. The UPDATE scope drops its iterator before changing
rows, invalidating indexes or publishing. No external pointers enter
the JIT. Exercise payload changes, key changes, duplicates, old snapshots,
caller rollback, foreign keys and worker failure.

### M39s native selection and replies

Traced both Batch::prepare entries, Worker::run, Plan::execute and
Plan::reply into the same generated scan. Each scope owns its positions,
and the table borrow spans filtering through final projection. A worker
clears its selection before every call, including a packed count. The
probe still selects the live version. Native loop exits distinguish
exhaustion from errors. An error after a partial result discards the
buffer and triggers existing batch rollback. COUNT(*) writes an integer.
Zero rows omit headers. Fixed column sites use validated widths 1–16.
Missing cells use NULL. Integers and booleans promote to float before
both ordering and projection. The Cow borrow never outlives its source.
The same comparator handles both row types. Numeric first-only selection
retains the first equal key. Other cases use stable sorting. Full results
preserve Unicode and embedded newlines. Header capacity arithmetic
saturates and caps speculation. Typed queries now retain an auxiliary
position per match through projection. The batch scratch retains the
largest capacity only until the worker finishes.

### M40f — inactive replica writes

Traced the elected writer, initial creation and backup staging through
Storage::publish. Each has exclusive publication access. Immutable tables
retain prior blobs. Changed bodies use the other slot for that position,
even after schema changes. Catalog parity follows generation. Pending
handles own the writes after their encoded buffers drop. A partial write
or failed open cannot expose a slot. The descriptor fallback can run only
when at least one file can be closed and it retries only the open.
Scoped threads borrow complete files. Result::and evaluates the sync
even after an earlier failure. Every started worker joins. Panics become
I/O errors on unwind. No new unsafe code, manual bounds or shared mutable
file contents. Syncs complete before either directory barrier. The
temporary manifest, rename, initialization and root sync are unchanged.
Engine::commit exits on publication error. Backup discards its private
staging directory. Recovery takes the publication lock and resolves the
manifest again. A lost reply after rename remains ambiguous. The tests
use only a private directory, bounded child waits and a process-local
descriptor limit. The FIFO reader remains open until primary exit.

### M39t — UPDATE staging and undo

Traced ordinary SQL and the prepared batch worker into Update::execute.
Primary keys and uniqueness are checked on the current table version.
A missing key proof, a CHECK, an FK or no bound assignments keeps full
candidate construction. Full candidates see previous staged rows. Both
paths use the existing native predicate and assignment programs. All
expressions see the original row. Last assignment wins for required
column checks. Zero matches leave the version alone. An absent target
column in a short stored row fails before any swap. A validation failure
returns through the emitted error exit. The scratch belongs to one worker
and is cleared on entry. No borrowed position or value enters undo.

Checked that the weak version token remains valid through the key checks.
Only touched key columns can invalidate a cell update's index. A duplicate
assignment may conservatively invalidate a restored key. All surviving
indexes discard packed values. Copy-on-write preserves shared snapshots.
The partition reserves undo capacity before swaps, then appends displaced
values. A later failure swaps every change back in reverse order before
truncating appends. Swapping a whole row between two cell updates restores
the right row for each earlier cell. No new unsafe code or raw pointer
dereference. The new identity test compares addresses only. The staging
and undo buffers still use memory proportional to the write set.

### M40g — publication failure regression

Traced publication_boundaries into the private writer and existing
Cluster, Client and Member guards. The startup database has generation 2
before tracing begins. The writer is the guarded child even under strace.
The shared readiness routine checks a complete log line and child status.
The commit helper requires EOF and exit 1 within bounded waits. The
trace check requires a single EIO on the exact file, directory or rename
pair. A worker count or syscall sequence change will fail this check.
The standby has loaded the previous version before the fault. Exact SQL
values after promotion rule out partial publication. Another commit and
cold start check recovery with the next set of inactive slots. A fault
after rename can expose the new state without acknowledgement. No
production fault hooks, protocol changes or global process controls.

### M39u — compact numeric equality candidates

Checked the bound probe through both native selection paths, mutations,
distinct numeric proof and packed counts. Each lookup must still use the
current table's weak identity. Signed zero is normalized by numeric_key.
Only whole values strictly inside ±2^53 use offsets, so differences fit
i64. All other values keep the ordinary hash collision and residual rules.
A sparse range aborts before allocation. A grouped range spans no more
than the input length. The last prefix entry remains the row count, each
backward scatter consumes an existing count and the resulting adjacent
starts delimit a stable slice. Empty intervals yield misses. Only occupied
groups contribute to distinct counts. Negative offsets and out-of-range
keys yield empty hits. The borrowed result keeps its single direct hit
stable through use. No new unsafe code or unchecked indexing.

Consecutive appended rows preserve the direct offset. Any interruption
or grouped append converts once to growable buckets. Unsupported data
discards the index and falls back to the scan. Key-changing replacements
discard stale layouts, and payload changes clear packed projections.
The allocation probes build the index during execute, check all replies
and include result allocation. The differential test checks 32 layouts
against full scans. Revisited bounded numeric precision, aliasing, sparse
key allocation, rollback, mixed data and duplicate order.

### M40h — Guest power loss

Traced the host from kernel and binary selection through copied runtime
dependencies, newc image, fresh regular disk, QEMU exec, marker deadline,
exit status and cleanup. The private directory and literal relative drive
name keep host block devices out of scope. The PID refers to the exec'd
child. The guest checks PID 1 and its sentinel before mounting. Traced
open and reader sessions, the blocked CURRENT.next writer and acknowledged
commit through restart. Only the fixture FIFO can be removed. Checked
exact private results, absence of a commit reply while blocked, complete
ledger IDs and both balances. Verified the wrong-generation failure and
repaired diagnostic truncation and the serial log creation race.

### M39v — Local index ownership across writes

Traced native Update::execute and publish_inserts to replace_rows and
append_rows, the cache, Db::table_mut and Partition::drop. Each Weak keeps
its allocation reserved, so pointer identity is sufficient without an
extra downgrade. Drop changed keys before taking the mutable table and
clear packed values on every retained key. External weak observers
still force a move. Live snapshots still force a clone. The unique
store borrow precludes interleaved cache changes. A token left empty by
unwinding is evicted by the next detach or lookup. Direct calls to
Db::table_mut still invalidate live indexes. Tested ordinary writes,
duplicate appends, unrelated indexes, external weak invalidation and
savepoint and transaction rollback. No new unsafe operations.

### M39w — Affected-row text

Traced the native INSERT, UPDATE and DELETE calls and the ordinary INSERT
SELECT, multi-insert, MERGE, RETURNING, UPDATE FROM and DELETE USING
branches to the shared mutation kind. Success counts are still computed
after validation and the storage error paths return before formatting.
MERGE retains its original order, separators and empty result. RETURNING
can extend the owned header for the projected values. The checked decimal
log handles zero and the largest usize has at most 20 digits on this target.
The probe prepares first and checks every row, including appended rows,
after timing. The mixed batch is divisible into four statements per cycle.

### M40d1 — HA result size and transaction publication

Traced member startup through Limits::load before lock creation. The
shared capacity counter still uses checked atomic subtraction. Session
and thread reservations release on drop. Batch consumption lasts only
until that request ends. Check the separator count before moving tables,
charge complete statement outputs on their lanes, and join every lane
before publishing partitions. An error unwinds the batch and the HA
session discards its entire private snapshot. Control commands and errors
remain available for recovery.

Traced general and direct SELECT, packed count, VALUES, RETURNING and
custom DDL replies. The formatter caps initial reservation and checks
remaining bytes before additions or growth. Text copies use complete
UTF-8 slices. A failure reaches the native error branch or returns the
same SQL error from the general writer. Session::complete checks every
successful payload before transaction retention or autocommit. The
embedded API leaves reply_limit unset. The existing unbounded memory
use of intermediates remains in I10. Simultaneous workers can each have
an unfinished output before charging the batch. The merged payload also
requires a contiguous allocation.

### M39x — Choosing the result writer

Traced ordinary SELECT through format_bounded and direct prepared output
through Output::start, field and count. Header reservation uses saturating
arithmetic and the smaller of the request limit and the estimate. Header
and field delimiters go through the same generic helpers in both paths.
The materialized path terminates even an empty row. Direct output writes
exactly one terminator at the last column. A rejected fragment never
increases the checked length, so subtracting that length from the budget
is safe. The unlimited sentinel is above the HA configuration range on
the supported x86-64 target. Returning text and typed row ownership are
unchanged. The test counter is thread-local and compiled out of release
products. No new unsafe code or changed transaction boundary.

### M39y — Ordered equality groups

Reviewed Plan::bind_with, resolve_order, Probe::bind, Projection::field,
OrderingPlan::first_in_order, Plan::run and the native filter and projection
loops. The binder rejects WITH TIES, offsets and non-unit limits. Column
indices are validated against the output width and resolved slots. Probe
returns positions from the borrowed live table, in source order, only
for side-effect-free predicates. No order proof outlives the borrow.
Missing cells, text, NULL, booleans and non-finite numbers keep the
existing full path. For accepted keys, f64 conversion and equal signed
zeros agree with the projected comparator. An inversion invalidates
the proof even when the row might later fail its filter. Equal values
preserve the first surviving input position.

A match is recorded before returning false to the native loop. That edge
continues to ranking and projection, including reply limits. No match
reaches the same projection with zero rows. COUNT and unordered scans
cannot set the early stop flag. The new test counter lives only in each
test thread. The one-worker harness runs on that thread. No new memory
ownership, unchecked offsets, external calls or executable mappings.

### M39z — Integer text conversion

Checked Value::write_text through Display, to_text, direct and ordinary
result writers, INSERT RETURNING and the header helper. The temporary
itoa buffer lives through the synchronous write_str call. The count
buffer in Kind::reply lives through push_str and supplies the exact
digit length for the owned string. The largest usize plus a fixed suffix
cannot overflow the capacity calculation. The converter has no dynamic
allocation, build script or required transitive dependency.

The existing exact f64 round trip excludes negative zero, fractional
numbers, infinities and NaNs. Large floats keep standard fixed precision.
Each digits or suffix write still checks the remaining bytes independently
and propagates failure. A partially rendered string stays local to render
or Plan::reply and never reaches a successful transaction response.

### M39aa — Two numeric equality keys

Traced the SQL pipeline, direct Plan and native Update through Probe,
RowCtx::slot and Lookups::probe. The binder processes the full conjunction
before allowing row skipping. It keeps two distinct equalities, with
both operand orders supported. Every retained position is checked by the
original native predicate. A previously built single-column index can
still supply candidates for a two-column probe. A paired index cannot
satisfy a different second column, a single-key uniqueness proof or a
packed measure request.

For each row Grid::build checks both cells, normalizes exact i32
coordinates and computes differences in i64. Area multiplication and
the directory length are checked. A coordinate outside either interval
cannot alias a neighbor. The scratch coordinates are dropped after
construction. Direct layout requires each position to equal its dense
slot. Grouped storage counts and scatters from an immutable input in
reverse, preserving original order. No unsafe code was introduced.

Traced detach and refresh through append_rows and replace_rows. A key
change on either coordinate drops the index, including replacement of
a full row. Other changes preserve the proof on the new version. An
append rebuilds primary hash buckets once and discards the rectangle.
Subsequent reads still check every conjunct. Unsupported primary data
discards the index. Snapshots and batch aborts continue to use the table
version and undo machinery. Weak handles do not retain the source rows.

### M39ab — Typed signed VALUES

Traced VALUES, INSERT and INSERT ALL/FIRST through values_list and
condition. Only a root unary sign with an immediate numeric literal
changes. A binary root, nested sign, NULL, string, column, subquery or
function remains as parsed. Integer negation is checked. A negative
zero is represented by toggling the sign on the float, without a cast.
An unrepresentable unsigned token remains subject to the existing lexer
limit. The parser neither reads the store nor invokes the expression JIT.

Insert::bind still admits only literal rows without defaults. The
existing column mapper copies the typed number into the target slot.
The prepared kernel validates the row and earlier candidates before
publish_inserts. Dropping the plan publishes nothing. A failure in one
worker discards changes in the other. The tests inspect the actual
integers separately from SELECT because projected integers currently
pass through f64 (I14). No new unsafe or unchecked indexing in the
engine. Test indexing is against the fixed fixture after execution.

Checked the quantity probe through Sample::start and finish and the
strace summary through the existing publication gate. Only the appended
rows start at -1. Neither update predicate matches those keys. The
Docker recovery script verifies the same two signed payloads before
and after member changes and still checks the open transaction and
acknowledged commits independently.

### M39ab1 — Wide integer precision

Traced plain eval, PreparedExpr and Templates through collect_vars,
instantiate and run. Literal widths have separate template symbols and
a wide literal stops the numeric emitter before it publishes a frame.
When a row contains a wide integer, run exits before calling the unboxed
kernel. The next row reloads all slots. The existing typed code uses its
bound slots and original integer literals. Strict preparation still
compiles this path before the timer. The PL/SQL MIR check declines
the numeric block when a wide literal occurs, so the typed compiler
emits the entire block. No block is replayed and no evaluator was added.

Checked cmp_val through joins, IN, ORDER BY, constraints and typed
operators. Integer to binary64 conversion is monotone. If its rounded
value compares equal to a float, the float must be integral. Converting
the tied float to i128 allows +2^63 and signed zero. Other outcomes
preserve the previous order, including existing NaN behavior. Candidate
hash keys still collide and the original predicate decides the match.
The packed loop does not recheck its group, so narrow_key excludes
the precision boundary even for floating group literals. The same rule
guards the packed measure, threshold and ordered early exit. Direct
projection borrows the wide integer. It never returns a borrowed table
reference to the client.

The largest product of two signed 64-bit inputs fits in i128, including
MIN times MIN. The divisor is checked before division or remainder.
MIN modulo -1 is zero with wrapping_rem. Negation and ABS widen first.
The result conversion reuses SUM's promotion rule. Exact integer storage
ends at the signed 64-bit boundary. Float operations, decimal literals,
and results outside that range can still be approximate. No new unsafe
code or unbounded allocation was introduced. Checked the recovered
signed payloads and the distinction between session rollback and a
process killed with an open transaction in the Docker harness.

## M39ab2a — Reusable batch replies

- Traced source validation, per-table ordinals, longest-queue assignment,
  worker-local append order and reconstruction. Each admitted statement
  has exactly one table and one completed end offset. A generic ORA error
  stops the lane. Bound reads and writes report errors explicitly.
- Checked the UTF-8 writer from reset to header, field, DML count and
  separator. Length checks precede append. Capacity can exceed a later
  limit without increasing the allowed payload. Each lane records only
  completed replies. No code reads uninitialized capacity or exposes
  unused bytes. The worker budget charges the delta once after writing.
- Reviewed scoped joins, partition publication, rollback, explicit and
  implicit transactions, session error state and socket lifetime. The
  pool has no reference to the database. Commit remains after the final
  payload check and before transport. A lost connection after commit can
  still leave the client uncertain of the outcome.
- The wire loop advances by actual byte count, retries Interrupted and
  reports WriteZero on a stalled writer. Empty payload slices are skipped.
  At most 128 nonempty slices reach each call. The session drops oversized
  idle pools after success or SQL error. Dropping the connection also
  releases the buffers. The owned API pays for the requested copies.

## M39ab4a — Local batch input

- Traced connect_batch through write_batch_request and the shared
  write_slices loop. The byte count uses UTF-8 length. Empty bodies
  send only the header. Partial writes advance the remaining vectors
  by the actual returned size. Both callers omit empty trailing vectors.
- Reviewed handle, with_batch, Session::batch and complete through the
  response write. Scope the input borrow to validation, parse, bind and
  execution. The result can borrow only external storage. The zero-byte
  branch does not wait for the next frame. consume advances exactly the
  validated length. The 16 MiB check precedes the usize conversion.
- Partial input stays in the reader until take consumes the exact bounded
  frame. read_to_string validates split UTF-8. An error returns from handle
  and drops the private session. Complete invalid input never reaches
  execution. Long inputs cannot permanently enlarge the scratch buffer.
- The test client now separates receiving from sending. Its existing
  one-request helper still calls the same length-prefixed receiver.
  The pipelined test sends several frames before reading and verifies
  the committed generation independently on a second connection's error.

## M39ab2b.1 — Streaming native projection

- Reviewed plan binding through the width and ordering kernel cache.
  Width zero stays on COUNT. Ordered sites retain stable positions and
  the live monotonicity proof. The generator selects one of 16 typed
  projection sites. The shared candidate helper still assigns ROWNUM
  from the source position and applies the original residual predicate.
- The projected field helper borrows the table until a cell is formatted
  or cloned for the owned result. The JIT back edge advances every
  candidate once. An error exits before finalization and the batch
  discards all workers' changes. Only successful statements record ranges.
- The largest candidate count bounds the number of decimal digits. The
  extra prefix never exceeds 19 ASCII bytes on a 64-bit target. For a
  nonempty result the provisional prefix is the candidate count. Replacing
  its rightmost digits preserves UTF-8 boundaries and suffix positions.
  Unused prefix bytes stay outside the recorded range. A zero hit count
  emits only the empty header. Saturation cannot create a reachable
  oversized allocation since String capacity is bounded by isize::MAX.
- Checked field writer errors, lane reuse, per-worker limits, aggregate
  separators and the HA byte count. An unfinished reply is never sent.
  The next execution resets the visible start, physical length and limit.
  The idle trim includes both endpoints of every retained range.
- Rechecked the concrete store cursor in direct reads, resident scans and
  mutation loops. The range end is fixed for the whole iterator lifetime.
  The indexed case only dereferences offsets below the bucket length.
  Mutations still stage updates separately while the cursor borrows the
  immutable version. The native site now observes exhaustion on the
  current candidate, including a residual miss on the last position.
- The separate layout experiment retains an immutable owner while both
  scratch layouts borrow its cells. Assert the same referenced addresses,
  mask bounds and per-sample sums. The known-shape control depends on
  the non-NULL fixture and stable column positions. It cannot be applied
  to arbitrary SQL without a proof of that property.

## M39ab5b — Shared Unix client replies

- Followed CLI option parsing through the shared session initializer,
  handshake, ordinary statements and whole batches. A refused handshake
  ends before sending SQL. The legacy path retains its frame and the
  client rejects a reserved handshake line in ordinary stdin.
- Checked placement after Session::complete. Only authorized, completed
  replies reach the slot. Explicit transactions can see their own work.
  Failed worker output and cross-session pool bytes never enter it.
  The consumption acknowledgement has no transaction semantics.
- Checked the producer allocation, seal order, ownership and failure
  paths. posix_fallocate reserves the bounded region before sharing.
  The receiving control length holds one int without alignment padding.
  MSG_CMSG_CLOEXEC and owning the fd before marker and truncation checks
  prevent leaks on rejected transfers. Check required seals before size.
  The kernel closes surplus descriptors on ancillary truncation.
- Saturating reply length includes all separators, with overflow outside
  the slot limit. The write cursor advances by exactly those lengths.
  The receiving map cannot shrink. Raw write handles interruption, short
  progress and errors without forming Rust references to peer-writable
  memory. Flush the locked output before raw writes and before ACK.
  Closing a socket drops only this mapping and its private transaction.
  A peer retaining a descriptor or a mapping can prolong its lifetime.
- After 4110426, traced both CLI modes to connect_session, including the
  missed Slot::receive call in wire::receive. Rechecked the server's
  separate error and success paths against timed-out and killed clients.
  The descriptor transport does not decide transaction outcome. A
  retained mapping remains visible only to a peer that already owns it
  or receives it from that peer. The trusted-local-client assumption
  and lack of a global limit on such retained mappings remain material.

## M39ab3c — Warehouse payment synchronization

Checked input bounds, scheduler, indexed and scan lookup, payment,
history placement, status, delivery, stock level, result serialization
and all six barrier waits. Payment amounts are at most 500,000 cents
and the initial cell magnitude is bounded by one billion. No signed
overflow is possible with 100 requests. Every worker writes one
subtotal, including zero if idle. Only worker zero accesses the final
cell after the barrier. The main thread joins before output. No later
operation reads that cell. Kept order-chain acquire/release unchanged.
The worker check fails on the old binary. Every count through 16 passed
on both seeds, including a separate single-CPU oversubscription run.

## M39ab3a — Version checks and worker-local index retention

- Checked Batch::compile, Worker::compile and run, the native call and
  error exits, Batch::execute_into, replies, Partition::take and Drop.
  One table maps to exactly one queue. The transition consumes neither
  a binding nor a reply ordinal. A failed statement exits before the next
  group. Earlier changes can still be reversed because the undo entries
  own their data. Only private indexes are cleared. Their candidates
  cannot outlive the mutable borrow held by the statement.
- Checked lookup_index through probe, packed_values and the distinctness
  proof. Both pointers denote sized Table values. The Arc borrow keeps
  one allocation live. An expired Weak still reserves its allocation and
  cannot spuriously match another table. An empty token after an interrupted
  edit cannot equal a real Table address. A sole live match is safe to
  skip during expiry cleanup. Multiple indexes retain the full sweep.
  Column, grid, density bounds, candidate order, residuals, FIFO capacity,
  and failed build fallback are unchanged.
- Checked append_rows, replace_rows, detach, refresh, the external snapshot
  path and aborted partitions. No change to key validation, copy on write
  or publication. The test counter is thread-local and absent from normal
  builds. No new unsafe code or byte arithmetic.
- After 0fc54f4, reindexed the Rust graph and checked 20 entry points.
  The graph associated unrelated map, first and push methods with
  lookup_index and missed a probe call in mlir::pipeline::Batch::scan.
  Reviewed that call, the residual and the collected results in source.
  Neither positions nor a version pointer escapes the scoped lookup.
  Verified the emitter exit on errors and the sole group release caller.
  No additional correctness defect. Track I16 and I17 independently.

## M39ac1 — Two-key grid read ahead

- Checked Grid::build via lookup_index and the native direct, pipeline
  and mutation callers. Each successful prior iteration pushes exactly
  one pair. The next row index plus eight cannot overflow because the
  outer slice contains nonzero-size Vec values and its storage fits
  isize::MAX bytes. Both the prospective row and column are checked
  using get. A missing cell only suppresses a cache hint. The existing
  current-row checks still reject incomplete or inexact keys and invoke
  the same fallback. The processor may ignore the hint.
- The x86-64 target guarantees SSE. The pointer is derived from a live
  shared reference without offset arithmetic. No value is read through
  the pointer in Rust and the hint cannot write memory or publish a
  result. Other targets retain the original loop. Extrema, area checks,
  scatter, stable slot order, transaction undo and snapshot lifetimes
  are unchanged. The new regression test checks both coordinate orders
  on incomplete rows and independently enumerates expected positions
  across the tail and lookahead boundary.
- After 20c2ace, traced 15 entry points and checked the compiler output.
  The graph attributes unrelated map, slot, next and get calls to grid
  construction. Verified the actual slice lookups in source and both
  bounds branches around the single hint in the release replay. A
  skipped hint falls through to normal row conversion. The existing
  direct and grouped checks consume only validated coordinates. No
  additional defect found.

## M39ac2a — Parameterized scalar ownership

- Traced the binding paths through Worker::compile, Templates::collect
  and bind, PreparedExpr::prepare, statement execution and both native
  ABIs. A template cache is per table. Its shape includes operator,
  column names, literal types and the wide integer distinction. Numeric
  and typed programs share the same owning Arc. Neither stores references
  into the parsed batch. Shape and symbol limits still route unmatched
  expressions through the local native binding.
- The numeric suffix is filled in the same left-to-right order as the
  emitter. The length of the original frame is the minimum required
  length. Slice checks in bind_constants and run_bound precede every
  external frame call. Evaluate fills the variable prefix before the
  machine-code call. A NULL, unresolved slot, wide integer or nonfinite
  result uses the typed JIT with the current site's inputs. No partial
  numeric frame is ever passed to the typed program. Unbound local sites
  still look up column names on demand.
- Reviewed zero, one, two and spilled literal counts and the independent
  numeric width bound. Inline storage moves owned values and drains the
  binder vector, and dynamic storage takes it. Slots after count are
  inaccessible. The two outputs of parts borrow disjoint fields. No
  extra unsafe block, aliasing, mutable shared scratch or new executable
  memory lifetime. Numeric code remains pinned until the final site is
  dropped. Cancellation and rollback still drop all unconsumed bindings.
- The measured free ceiling covers allocations created before execution.
  The previous release failed at one and four workers and at all three
  mixed-reply sizes. The allocation and byte controls remain independent.

The end-to-end review checked the generated width-two scan and the
numeric and typed entry points against the frame bounds. The cost script
failed on all five old cases and passed on the new report. A new
performance issue remains in the per-row predicate path, tracked under
I16 with the old and new disassembly and controlled retest plan.

### 246af59 post-commit review

Reindexed src. Traced 27 entry points after resolving the three inline
test names in the graph. The index assigns a spurious Buckets.len to
the binding path and Table.default to the expression fixture. Checked
those as Vec::len and Column::default in source. Reviewed both callers
of the numeric helper and the generated and typed kernel lifetimes.
The shared frame is shortened before its pointer crosses the ABI. Every
numeric variable is filled or exits before the call. The typed exit
sees only initialized literals. Draining and taking owned literals
leave binder scratch reusable or empty. Where graph edges stop at
typed aliases or native callbacks, followed Program::with_inputs,
Worker::compile, Plan::run and Update::execute directly. No further
correctness defect found. I15–I17 retain the timing observations.

### M39ac2b pre-commit

Inspected Prepared::evaluate, run and run_bound, PreparedExpr::with_inputs
and eval_jit. The only change asks the compiler to inline the numeric
helper. Both callers keep the same owned frame or checked subslice,
schema slots and result type. Every early return remains before the
native call or before conversion of an inadmissible result. The
generated function pointer remains live through its Arc. Neither the
numeric ABI nor the provenance or length of its arguments changes.
The diagnostic assembly check first found a call instruction in each
of the two mutually exclusive branches. Each row takes at most one.

### 4f76f99 post-commit review

Reindexed src and checked all 27 traces including both callers of
Prepared::evaluate and the bound, local and typed execution paths.
The index associated unrelated Lane.get and Parser.next methods with
the scalar. The actual accesses use checked slices and an iterator
over the immutable compiled variable names. Rechecked slot resolution,
ROWNUM, wide values, early exits and the Arc lifetime through Code::entry.
Compared the two earlier helper calls with the direct generated entry in
the release caller, also present in the live capture. No new correctness
issue found. The historical update and formatting controls remain open.

### M40i pre-commit

- Reviewed handle, with_batch, Session::execute and batch, complete,
  Transaction::finish, Engine::commit, Storage::publish and mapped sends.
  Ordinary tokens use the lexer's first normalized identifier for DML
  admission. Parsing sees routines from the chosen snapshot. An explicit
  transaction keeps its private snapshot and acquires no writer turn
  while waiting on client commands. Statements with sequence or routine
  effects still check their original generation on publication.
- The batch is parsed before choosing its autonomous snapshot. Input
  errors still abort open transactions. Worker counts are checked before
  subtraction, single-lane batches start no threads, and all parser
  threads have joined before the admission wait. The failed worker-limit
  test exposed a held reservation. The fix drops that reservation and
  requires fresh capacity after admission. No write can precede that
  second check. The reservation covers preparation and execution, ending
  before durable publication.
- The writer turn is held through private validation and the existing
  publication mutex, file lock, replica syncs and generation replacement.
  It is moved through the normal result path once. Every error or unwind
  releases it. Read-only operations hold no turn. Commit contention on
  an explicit transaction still checks the original base. Reply writes
  and mapped ACK waits run after the turn drops.
- Writers::enter publishes a single private OnceLock to a FIFO under a
  short mutex. Turn::drop pops exactly one waiter and keeps the busy
  flag set across handoff. A signal before wait is retained. The final
  owner clears the flag under the same mutex. No user code is called
  under the queue mutex. At most one waiter per admitted connection.
  No new unsafe operations, pointer arithmetic or storage format changes.
  A long or stuck writer can still delay later writers. Socket timeouts
  do not cancel execution.

### 2198133 post-commit review

Reindexed src and tests. Traced 29 entry points including writer
admission, drop, both session paths, completion, publication, the mixed
client fixture and the retry-aware durable oracle. The graph associated
unrelated map, collect and drop methods with Option, iterators and
guards. Checked the actual calls manually, including VecDeque ordering,
OnceLock handoff, worker reservations, statement errors, file lock
failure and the Reader/Writer generation boundary. A queued writer
enters the committed snapshot only after handoff. The explicit path
keeps its original base. No wait on client input or output occurs in
the protected scope. The test harness retries only definite conflicts,
then checks every sample to reject even one such retry. No additional
correctness defect found. Admission does not cancel queued writes on
disconnect. Documented the live probe and the remaining latency and
storage work.

### M40j — Bounded append publication, before commit

Reviewed Engine::commit under the publication lock, initial creation,
standby refresh, promotion and backup. A table at a different position
is compared to the former occupant of that position. Pointer equality
retains both descriptors. A different table must match the name,
serialized metadata, row widths and all stored variants and bits
before the old base can be retained. The saved offset is the length
of the immutable base. Recovery validates the offset against that
base. Successive appends include all rows from the offset, preserving
earlier appends even when the other suffix slot is reused.

Slot choice follows the prior descriptor, never catalog parity. A
fallback rebase only replaces the inactive full file. A fresh suffix
after that rebase has no live suffix to overwrite. SizeLimit selects a
full write. Other serialization and I/O failures propagate to the
existing fail-stop path. The ordered file, directory, staged manifest
and root barriers still protect publication. Decoded data replaces a
snapshot only after every component validates. The backup reads under
a shared lock and writes a full image into an independent directory.

No new unsafe operations. The storage directory remains trusted.
Checksums detect damage and do not authenticate data. The generation
and size checks cannot protect against malicious local file replacement.
Reusing a base does not repair a damaged replica. The data and metadata
are compared under the current schema. A future Table field or format
change must revisit the append proof and version compatibility.

After 773be03, reindexed both trees and checked the two-hop graphs
for 34 entry points. Confirmed calls from serve, Engine::commit and
copy_snapshot to publish, from refresh to Image::load and from both
image paths to the existing pair operations. The graph incorrectly
linked iterator map to Slot::map, len to index buckets and fs::read
and fs::write to benchmark methods. Verified these edges by hand,
including serde tuple and struct ordering and bincode size limits.
Checked client shutdown, standby lock takeover, damaged components,
independent backup lifetime and the power guest barrier. Capture 62
confirms the live upgrade, recovery and byte checks. No further defect.

### M40k — Directory lifetime, before commit

Traced publication from Engine::commit, serve and copy_snapshot.
The initial and backup snapshots start without evidence of durable
slot names. Refresh replaces the in-memory snapshot only once all
components load. A loaded snapshot carries no local proof, even when
the last writer already synced both directories. A standby holds the
publication lock while refreshing and refreshes again at election.
It can never inherit the previous writer's proof. A failed publication
stops the writer before a later commit could reuse partial work.

A previous successful local publication permits open_slot to truncate
existing inactive files without creating names. ENOENT sets a sticky
flag for the rest of this publication. Later opens can create files
because both directories will sync. A partial flush frees handles only
after sync and never clears the flag. A failed open other than descriptor
exhaustion, a failed write or a failed sync exits through the existing
error path. The new helper retries just the exhausted open after flushing
its own outstanding handles. A zero-handle group cannot release capacity.

finish drains all file syncs before either directory opens. The existing
scoped helper joins all started work, falling back to caller execution
on thread exhaustion. At most nine helpers are active at once. The
manifest cannot start until both required syncs finish successfully.
Only a successful rename and parent sync yield the next local proof.
No wire, table, manifest or backup layout changes. No new unsafe code.
External namespace mutation while the database is live remains outside
the private-directory contract.

Reviewed the path-filtered fault harness and delayed trace. Each
injection checks the failed syscall and its descriptor path or both
rename arguments. A cold read after one successful follow-up commit
verifies the recovery decision. The slot recreation test moves only a
disposable inactive file. The guest blocks on a FIFO after the required
barriers, before the staging write. Both original and reused-slot
interruptions preserve prior ledger entries. Acknowledged generations
4 and 8 recovered with the expected balances.

After 8742651, reindexed src and tests and traced 43 entry points.
The graph associated the open closure with Storage::open, error.kind
with an MLIR operation and file writes with the shared slot. Checked
the actual closures, macro and calls directly. The Rust Unix backend
maps the no-create branch to O_TRUNC alone and File::create to O_CREAT
plus O_TRUNC. Verified that the commit, bootstrap and backup paths
all use the same finish barrier. Reviewed the filter, merged trace and
guest call sites against capture 63. No additional defect found.

### M39ac2c pre-build trace

Traced the prepared SELECT, generic SELECT and UPDATE callers through
Probe::bind, equalities, Lookups::probe, lookup_index and Index::positions.
Only a pair of different bound equality columns supplies the second
slot. Uniqueness proofs and packed filters pass no second slot.
Grid::build bounds both axes before allocation. Mixed or sparse input
falls back to primary buckets or a scan. A missing secondary dimension
requires the native residual to reject a wrong-zone candidate. No
candidate escapes the borrowed index. detach checks both indexed
columns, refresh updates version tokens and duplicate append promotes
the direct bucket to a hash map. Partition rollback restores displaced
cells before truncation. The change adds no unsafe code, lock, buffer
or external interface. The existing eight-index cap remains in force.
Checked the test through parse_batch, prepare_executable, reply_into
and the direct VISITS counter. Red at 24 visits, green at two.

Debug and release each passed 207 default tests. Additional live
comparisons covered 2, 7, 8, 9, 10, 16, 32, 63 and 64 rows with
one, two and four workers. Verified 6,048 SELECT, COUNT, INSERT and
UPDATE statements plus snapshot checks per binary. The previous
release and both new builds agreed byte for byte, including sparse
wide integer collisions, signed values, mixed text, NULL and UTF-8.
The standalone transaction issue is independent and recorded as I20.

M39ac2c post-commit ae166a2. Reindexed src and tests and checked 25
entry points. The graph attached Vec::push to an emitter method and
omitted some probe callers. Checked the actual Vec, direct and generic
plans and mutation code manually. The lookup floor gates creation and
reuse. The single-key caller cannot acquire a grid for uniqueness.
The release regression and live duplicate append/rollback matched.
No new defect in this change. I20 is independent.

### I20 pre-build trace

Compared the shell stdin loop and run_sql_with with HA Session::execute.
Both pass the lexer's complete token vector to starts_transaction.
Quoted words, lexing errors and a body after BEGIN do not satisfy the
guard. Repeated semicolons retain HA behavior. No syntax tree is
executed. Actual blocks continue through the existing native compiler.
The aborted-session gate still precedes transaction entry. A duplicate
start returns ORA-01453 before changing savepoints or cloning a snapshot.

The existing public Store::begin delegates to try_begin. The latter
clears obsolete savepoints only when the transaction was inactive.
A new snapshot shares immutable table Arcs until the first edit.
finish_statement defers legacy persistence while this snapshot exists.
Commit saves before releasing it. Rollback restores the snapshot.
The standalone CLI drops uncommitted state at EOF. The legacy JSON
writer still lacks replicated durability. The lower-level mutate helper
calls save explicitly and is outside the standalone SQL path.

The new shell, directory, library and HA regressions failed on the
previous engine and passed after the fix. Debug and release each
passed 211 default tests. Replayed the ledger with tracing and verified
native SQL mutations, grouping, PL/SQL expression and block execution.
SIGKILL after an acknowledged private insert retained only committed
data at restart in the tested JSON directory. The independent HA gate
passed publication faults, mapped and stream recovery, Docker failover
and six guest boots. No changes to table or wire formats.

I20 post-commit 10d1975. Reindexed source and tests. Reviewed 34
graph entry points and checked the snapshot clone and Vec::clear
directly because try_begin had no resolved outgoing edges. Only the
two session paths call starts_transaction. Rechecked the HA aborted
gate, explicit transaction lifetime, token reuse and native block
dispatch. The local shell and library use the same Store and neither
retains an uncommitted table after a process restart. The test cleanup
is confined to the disposable process directory. No new defect found.

### M39ac2d pre-build and regression review

The prepared and direct SQL paths bind a projection and an optional
ordered result. Plan::run borrows the active table Arc and probe group
for a single execution. The lookup returns a scan on an unsupported
index and a distinct empty candidate list on a proven miss. The new
ProbeGroup pairs the borrow with that index's proof vector. The
original probe interface consumes only the candidate positions.
Grid and primary buckets still return stable table order.

The generated single-key FETCH FIRST loop stops on the first passing
row only after a complete numeric proof or a cache hit. No row values,
candidate addresses or winning positions are retained as query results.
The first source position identifies one disjoint, nonempty bucket
until membership changes. A sort direction or physical column change
cannot reuse a different proof. Unknown, unordered, NULL and wide
values fail the original narrow numeric guard and never populate the
cache. Proofs stop growing at 32. The short-group guard precedes the
first position access. No new raw pointers or memory fences.

Traced detach and refresh through payload and key changes. A changed
grid axis or primary key discards the index. A row replacement drops
all order proofs. A cell replacement drops proofs using that column,
including equal-looking rounded keys. Appending clears all before any
promotion. Cached entries cannot survive an unrelated Arc version.
The exact first-match tests verify tied order, two interleaved groups,
payload changes in both directions, sort changes and append. The store
test bounds proof growth and checks manual replacement and rollback.

Post-commit review of e785bf1

Reindexed src and tests and checked 32 graph entry points. The graph
associated Option::map with the shared mapping method and missed two
function-pointer uses of into_positions. Source confirms these borrow
the same index positions, including a proven miss. Mutation and pipeline
use the slice interface. Direct execution drops the mutable proof borrow
before entering native code. Checked packed-count bypass, append, grid
promotion, version eviction, replacement and undo. A group cannot borrow
past mutation. No new unsafe operation or unbounded growth. No incorrect
result found. I21 tracks the small row timing controls.

### M39ab5c — Direct single-statement reply output

Checked the native statement entry through execute_select and both
callers of general_rows. Typed requests, PL/SQL query consumers,
subqueries, CTAS and derived-table recursion retain owned rows and
column names. A direct text request binds once. The same kernel and
predicate select rows and provide source references for the duration
of each field write. The text destination outlives the generated loop.
An unsuccessful write drops the private string. The generated error
exit bypasses subsequent rows and the normal count fixup.

The header has at most the candidate count's decimal width. Successful
correction skips only ASCII digits. The standalone String drains this
prefix, a no-op when widths match. The batch still consumes take_range
and never finishes the whole arena as one standalone reply. The bound
on visible bytes survives the shorter prefix. Empty results use a zero
header. Checked the mapped length flag, admission, transaction outcome
and ACK sequence. A rejected standalone reply cannot reach Slot::send.
No unsafe operations, transport format or synchronization changes.

The new meter samples the parsed single statement separately from
typed rows and prepared execution. A warm run checks exact text first.
The report requires timed, traced and metered samples for each size.
A growth to one allocation per returned row fails the guard.

Post-commit review of f2c27d8

Reindexed src and tests and checked 35 graph paths. Corrected the
exec_stmt path to sql.mod.exec_stmt and read the statements macro arms
for SELECT and compound queries directly. The graph does not expand
these calls. Its Slot::map edge from general_rows is a name collision.
Only HA delivery has the negotiated slot. Confirmed that finish has
only standalone and render callers, while batch ranges use take_range.
Checked early exit and byte counts through Session::complete, inline
errors and the ACK branch. Reviewed meter warmup and allocation guard
against all sizes. No new correctness defect found.

### M39ac2e — Write constraints by table group

Before compilation, traced Worker::compile and run through the emitted
group boundary, Insert and Update, Frame::execute and stage_update,
the full validators and Store publication. A batch exclusively borrows
the store, rejects DDL and keeps each table in one group. Each group
has one queue entry, even with no writes. The next boundary drops
only the finished entry. An error exits the worker and the partition
retains its undo entries until batch success. The rules hold positions
only, with no table, expression or row pointers shared across workers.

Checked the previous required-column and unique key ordering against
WriteRules. Inline and table constraint keys use the same resolution
as before. NULL, simultaneous assignment, duplicate target columns,
short stored rows and column-before-table CHECK order are unchanged.
Indexed misses have no candidates. Live distinct proofs still precede
the final position borrow. Only unproved keys are scanned against the
visible staged image. A full candidate remains necessary with CHECKs
or references. Insert checks the visible prefix. Explicit table-level
and foreign key checks still use live rows. Delete has no write checks.

Checked INSERT SELECT, MERGE and UPDATE FROM against the bound target.
For multi-table inserts the first row for each actual destination creates
one staging entry. Each later row uses the same rules and staged prefix.
Only the final loop publishes. A duplicate, failed check or NULL on any
branch returns before publication. No new unsafe code or indexing with
unvalidated row offsets. The new grammar finding is tracked as I22.

Post-commit review of 71e22a2

Checked 41 graph entry points after reindexing. Resolved graph
associations for Self::default, map, collect and get against Rust
source. The scalar expression cache and reply lane are not part of
the key iterator. Checked every write path through the same validator,
including the first INSERT ALL row per table, live distinct proof,
failed lookup, assignment to a key and discarded worker frame. No new
correctness defect found. The separate I22 target parsing gap can
silently accept an unknown column before the validator sees it.

### I22 — destination binding and atomic MERGE

Before compiling, traced direct SQL and the embedded parse_stmt route,
alias selection, two branch lists and their expression vectors. The
parser consumes an optional owner and dot and validates the owner
against the alias or bare table. It transfers errors to the embedded
statement as well. A missing equals sign fails before execution.

Both vectors of indices are built from the destination schema before
loading any source. Each zipped assignment reads the same pre-update
image. A missing stored cell exits without publishing the staged copy.
Explicit inserts write within a vector sized from that same schema.
Existing source matching, row constraints, statement finish and HA
generation changes are unchanged. The independent SELECT issue is I23.

Post-commit fdad8f6. Reindexed both trees and traced 35 entries.
Verified the missing execution edge through the statement macro,
the PL/SQL substitution route and the rollback-only HA response.
Iterator collect and map edges attributed to template collection and
shared mappings were Rust library methods. No additional I22 defect
found. Capture 69 shows the live CLI, HA, test and recovery controls.

### I23 — quoted read columns

Traced the lexer through the quoted token path, SQL spelling and the
native expression key. The final name is borrowed unless a doubled
quote needs decoding. Prefix lengths used in replace_range come from
a slice of the same string and end at a valid UTF-8 boundary. Binding
uses no unsafe code. Case-preserving comparison and source-owner
selection are shared by the projection, numeric and typed binders.
Partial joins defer unmatched owners. USING retains full leaf names
before pruning. The alias pass runs only while parsing, with no access
to row values. Nested queries finish with the enclosing alias scope
restored. Quoted stars and star-shaped aliases bypass wildcard expansion.
The ordinary generated expression and strict prepared entry points
consume the resulting slots unchanged.

Post-commit 912c62f. Indexed src and tests and traced 37 entries.
The graph linked the local bind closure to WriteRules::bind. Source
confirms the only external call to bind_projection is the SELECT
parser, with recursive calls on child expressions during preparation.
Checked lookup index, native numeric slot, typed program, filter, join,
projection label and wildcard consumers. Identifier decoding borrows
from the expression only during binding. Stored slot numbers outlive
no replaced schema in the tested paths. The new key spelling does
not expose a mapping or change acknowledgement order. Capture 70
verifies the separate processes and the final CLI syscall counts.
No additional defect found within I23. Wider name coverage remains
in the I24 plan.

### M39ac2g — Prepared publication and rollback

Reviewed the reference STOCK writes, Worker::compile and run, the
single-use Batch, standalone UPDATE, native mutation frame and
WriteRules, version proofs, replacement swaps, partition transfer,
Drop and the allocator fixtures. Slots are assigned in the same
order as a worker takes its groups. The original catalog index only
selects the source Arc. No partition can run DDL. Standalone binding
resolves a synonym once. The vector reservation uses a saturating
estimate capped at one MiB per table. Ordinary Vec growth handles
a range. Staging reads an immutable table and uses just the current
suffix for counts. Validation failure cannot apply the suffix.
Detach checks only that suffix, preserving or expiring index tokens
as before. External readers force copy-on-write. Each swap advances
the applied prefix before another swap can occur. Drop unwinds that
prefix before truncation, including a replaced appended row. The
journal lives in the owning worker, and no raw pointer or manual
memory ordering is involved. Reviewed the ordinary execution path
and counters separately. The existing unresolved destination and
derived-name defects I25 and I26 are independent of this change.

Post-commit d1a72a2. Reviewed 42 graph roots. Verified that Drop calls
Replacement::swap over a Vec prefix (the graph guessed Buckets::len),
and the worker executes the emitted callbacks through MachineCode::run.
The two production UPDATE call sites each supply the corresponding
table and journal. The direct test callers use a fresh journal. Checked
the live terminal in capture 71. No additional journal defect found.

### I26 — Private derived relation catalog

Traced Parser::parse_with, SELECT binding, both typed and formatted
entry points, materialization, nested SELECTs, view lookup, synonym
resolution, table versions and HA publication. WITH inputs now precede
inline queries that consume them. Queries without derived relations
or referenced views retain their original Store and lookup cache.
Materialization borrows the caller immutably and clones catalog metadata
and Arc handles, preserving reply limits. It binds definitions after
evaluating them and removes shadowed names only from the private
catalog. A view is taken out before expansion to prevent recursive
re-entry. Success, a failed dependency, a window return and an unwind
all drop the private catalog. Returned values own their data. A later
write can publish only the outer catalog. Column inference retains
the existing heuristic and full SQL type inference remains open.

Post-commit 388545e. Reindexed src and tests and traced 33 entries,
including the original definition of the re-exported pipeline::execute_ops.
The graph associated iterator map with shared Slot::map and catalog
lookup with Op::table. The source uses Iterator::map and Db::table.
Checked typed INSERT SELECT, MERGE, subquery and cursor consumers and
the formatter. None retains the temporary catalog. Capture 72 shows
the restored balance after another table changed. No additional
publication defect found.

### I25 — DML destination slots

Reviewed the two prepared batch modes, standalone and procedural
dispatch, native INSERT and UPDATE callbacks, SELECT consumers,
RETURNING, UPDATE FROM, MERGE and conditional inserts. A missing
slot returns the original identifier error before any worker runs.
UPDATE collects the expressions in the same order without a second
slot vector. INSERT SELECT moves owned values through the same row
builder used by expression inputs. Named omissions remain distinct
from explicit NULLs. Slots come from the target schema. Source SELECT
runs with scoped catalog changes as established in I26. A short stored
row yields ORA-00947 in UPDATE FROM. Multiple aliases of the same
table share one destination, validated in source order. Publication
only occurs after the last branch succeeds. Existing arity and
case-folding semantics remain unchanged. Reviewed the HA failed
transaction state and the generation and value checks across restart.

Post-commit 84f44f4. Traced 44 roots. Checked the apparent links from
Update::bind to Insert::prepare and Emitter::bind. Source uses the
passed expression closure and Probe::bind. write_slots collects a
fallible iterator, independent of Templates::collect. Reviewed slot
lifetimes at the two Worker callbacks, shared row construction through
all four callers and borrowed published rows at RETURNING. The
malformed target never reaches the write kernel. Capture 73 shows
both peers still at five after cold recovery. No new defect discovered.

### M39ab5c — Warehouse transfer evidence

Reviewed the shell option, client and member lifetimes, batch length,
single-use read-only mapping and output path. The new verification
switch is local to the disposable test process. It traces one CLI
with stdout redirected to a regular file and compares the entire
result first. Successful socket reads are summed, so a short header
read is permitted. The SCM_RIGHTS handshake is independent of those
bytes and the read-only mapping is verified separately. An unexpected
body, descriptor, absent mapping or incomplete export fails the test.
The recovered ordinary and mapped queries must both leave generation
3 unchanged. Without the flag no tracer is invoked. Only the child
started by the existing durable script is killed. No service protocol
or mapping lifetime changed.

Post-commit fb0329b. Traced 19 Rust entry points with the server
handlers under ha.mod. Read both harness files, followed the actual
commands to connect_session and matched send_mapped to Slot::send.
The graph linked take and flush to unrelated methods. The client
uses Read::take and StdoutLock::flush, and acknowledges only after
the CLI write succeeds. Verified the trace parser counts the
one-byte handshake separately and the eight-byte header once even
if split. Capture 74 shows the final process checks on both seeds.
No new protocol defect found. The test requires Linux strace with
descriptor decoding and a regular file for client output.

### M39ac2h — Lifetime of bound assignments

- Batch::compile enumerates each original index once, builds table
  groups and assigns each whole group to one worker. Worker::compile
  sums the lengths of the disjoint owned SET lists for capacity.
  Each source item occupies nonzero memory. The number of items
  already stored in those separate vectors fits in usize. The sum
  is a reservation, never an unchecked access or an emitted address.
  No assignment pointer survives a push. The group delta supplies
  the partition's single-hit undo hint, which can grow for scans.
- Update::bind resolves destinations with write_slot. If any bind or
  strict prepare fails, the caller discards the entire unpublished
  buffer. Both binding modes and standalone SQL use the same range
  builder. Neither callers nor generated code can select another
  worker's range. Frame::new also serves INSERT with an empty slice.
- Worker::run moves its bindings once. Each UPDATE consumes its
  original predicate and borrows only its own checked slice. Row
  evaluation still sees the old row for every right-hand side.
  Native stage_update uses the last repeated destination for required
  checks. Zero-width updates cannot enter the cell-count division.
  Constraint and uniqueness paths retain full candidates when needed.
- Store::replace_rows applies checked changes only after staging.
  A later worker, output budget or DML failure leaves publish false.
  Partition drop reverses the applied prefix. Reply lanes own their
  storage independently. On success the assignment storage outlives
  the last expression evaluation and is destroyed before execute_into
  returns. It retains expression state longer than individual UPDATEs
  did. The fixture and meter include this cost.
- The new regression compares strict and ordinary preparations to
  sequential SQL and checks misses and all three final tables. The
  allocator check sees the complete single-hit execution interval.
  No new unsafe operations, descriptor handling or synchronization.

Post-commit 360d349. Reindexed src and tests. Traced 40 roots
through both Batch preparation modes, the worker callbacks, operand
and constraint binding, table mutation, undo, allocation cases and
durable replay. Checked the graph's unrelated Column::len and
ColumnRef::matches edges against the actual slice method and matches!
macro. No unchecked address or cross-worker lifetime was introduced.
The optimization retains prepared expressions until worker exit.
See I28 for the repeatable single-worker cost.

### M39ac2j — Local expression publication

- PreparedExpr::new builds a private numeric entry when supported
  and a pending typed program. Analytic window_projection and
  hierarchical_rows call inputs only on fresh local expressions.
  Binding substitutes opaque inputs before either execution path.
  The program binds names to one stable schema on first use.
- Strict prepare and a lazy numeric exit both use LocalCode::kernel.
  The fallible call completes before replacing Pending. An error
  retains the IR, native entry and bound state. Success transfers
  ownership to TypedCode and future preparations reuse that entry.
  Checked expression/lower.rs. Compiler::emit clones each instruction.
  Compiler::step accepts owned static closures. MachineCode retains
  the operand storage. Dropping the old IR leaves no borrowed pointer.
- Numeric evaluation remains first even after a typed exit. The
  bound native variables, scratch stack and mutable argument frame
  persist across changing row types. The shared template uses the
  original OnceLock and private per-site arguments. No additional
  allocation, unsafe operation or cross-thread mutation is required.
- Inspected direct scan predicates, grouped aggregation, the general
  pipeline, assignment staging and strict worker binding. They see
  the same value interface. Changing the enum does not affect stored
  rows, the wire format or the persistence format. The unit checks
  compare exact variants and values and exercise both routes to
  publication. The size limit is specific to the x86-64 build.

Post-commit 74fc78a. Reviewed 45 entries after indexing source and
tests. The index flattens the two inline test names into sql.prepared.
Resolved both by their recorded identifiers. Followed both kernel
calls through the actual emitter and direct worker callbacks. No
lifetime, bounds or error-publication defect was found. The compiler
emitted an extra tag check on shared calls. I16 and M39ac2k track
the warmed scan regression.

### M39ac2k — Bind local kernels after dispatch

- Entry points remain PreparedExpr::prepare and with_inputs. Both
  now match Binding once. For a local scalar, LocalCode::bind_schema
  borrows the same numeric entry and pending IR. An unbound program
  resolves slots once. The bound flag skips repeated work until
  LocalCode::kernel publishes its immutable replacement.
- A numeric exit leaves the pending program available. The first
  typed evaluation compiles it, preserving numeric state. After
  publication bind_schema skips the native typed variant. An error
  during publication still leaves a bound program for the caller.
- A shared site receives an already bound template from Templates::bind.
  It previously entered a conditional binder that could never mutate
  this variant. Its writable frame remains private and the shared
  typed kernel still comes from the same OnceLock. The direct scan,
  mutation, hierarchy, window and resident callers are unchanged.
  No new unsafe calls, locks, buffer writes or lifetime extensions.
- In the release row probe with_inputs previously compared the
  shared enum tag at offset 0x30 and again at offset 0x74 from entry.
  The new binary compares it at offset 0x1e and falls through directly
  to shared argument handling. These are build observations only.
- Disposition. This is the review of the rejected M39ac2k trial.
  The released code remains at the M39ac2j implementation. The
  extra tag comparison was not sufficient to explain I16. No
  product-code change from the trial was accepted.

### M39ac2l pre-commit trace, 2026-12-28

- Grid::build validates exact signed coordinates, checked dimensions and
  the area cap before dispatching. The direct case still precedes the
  run attempt. Adjacent, nonempty chunks partition the gathered pairs.
  The checked u32 row count bounds every exclusive end. A second visit
  to any cell returns to stable scatter after dropping the directory.
  A key missing either axis, a hole and a zero-length hit cannot produce
  an out-of-range position.
- Index::group, Lookups::probe and ProbeGroup supply an explicit empty
  hit on a miss. No index still means full scan. A run starting at zero
  cannot be mistaken for an empty slot. Primary-only evidence for
  distinct_numeric_column and packed_values excludes two-column grids.
- Frame::candidate and resident::scan both receive absolute positions.
  The header retains the original hit count through exhaustion. The order
  proof reads the first row from a clone only for at least 64 candidates,
  then verifies the entire source. A hit still runs the native residual.
- Update::execute checks misses before key proofs and reacquires the
  group afterward. Detach tests both coordinates. Append promotes the
  grid to primary buckets, changed keys trigger invalidation and rollback
  retains the old snapshot. No client receives a table pointer. The
  existing shared reply copy and acknowledgement path is unchanged.

### 2bb9a40 post-commit review, 2026-12-28

Inspected 51 bidirectional graph traces across src and tests. Checked
generic method names against source. For example, the length inside
Grid::runs belongs to the coordinate slice or its chunk. The graph
also offered Buckets::len, which is not called there. Traced from the
candidate, resident and mutation callers to the bound check and back
through rollback and key changes. In particular, the single-column
lookup cannot accidentally consume a pair run. The order proof uses
a cloned cursor and leaves the stream at its first hit. The nonzero
start test and both live CLI profiles verify the original count. No
new correctness issue found. The performance findings remain in I16
and I27. Capture 78 was inspected and the release still matched the
measured executable.

### M39ac2m pre-commit trace, 2026-12-28

- The numeric cache key still includes the ordered variables and
  emitted instructions. The per-table template or local Prepared
  owns the bound inputs. Rebinding replaces all of them. Sharing a
  Code never shares a table or a row number.
- RowNumber has priority over a same-name column, as in the previous
  loop. Read rownum only if positive. Missing columns, short input,
  wide integers, NULL and text return to the typed executable. Numeric
  conversion and non-finite result checks are unchanged.
- run_bound truncates the per-site frame to the prepared extent. The
  prefix length comes from the compiled variable count. Both the bound
  and one-shot iterators cover the entire prefix or return early. No
  constant is overwritten. No raw pointer outlives the Arc or call.
- The new test walks missing and valid schemas with the same cache
  entry, separate unbound and shared calls, unavailable and changing
  row numbers and values that require the typed ABI.

### 4afd55f post-commit review, 2026-12-28

Inspected 45 bidirectional graph roots, including the three sql.mod
entries resolved after the initial index lookup. Checked generated
closures and generic edges against source. NumericInput::read calls
slice get on row.vals. It does not read from the reply lane suggested
by the graph. The only non-test run_bound caller uses Arguments::parts
and the kernel's checked frame length. The short-frame test passed.
One-shot evaluation still uses the current schema and no slot vector.
The new test verifies separate bindings sharing an executable. No new
correctness defect found. I16 and I27 remain open. Verified that the
release in capture 79 matched the measured executable.

### M40n pre-commit trace, 2026-12-28

- Checked Session::batch and Transaction::finish through Engine::commit,
  Storage::publish, write_table, write_pair, open_slot and finish. The
  writer holds the publication lock across all groups. Before any
  eleventh data open, the first ten must have synced successfully.
  Only a newly created private marker can occupy slot eleven.
- If a file open runs out of descriptors, open_with_flush synchronizes
  and drops the current group before retrying. The retry cannot turn
  an existing marker into a fresh one. A prior marker, first election
  and new replica names preserve the original order. No change to the
  trusted, private storage directory requirement.
- On an encoding, write, open or sync error there is no rename.
  sync_files joins all helpers even after error. Startup and promotion
  read CURRENT, and a leftover CURRENT.next cannot publish itself.
  A root sync failure after rename still has an uncertain outcome.
- Checked the 12-table descriptor test, four-table traced group, two
  independent processes, injected fault and exact cold contents. The
  test reads an ASCII syscall trace at the offset saved after warm-up.
  No production timing hooks or disk format changes.

### 20119a6 post-commit review, 2026-12-28

Reviewed 30 bidirectional graph roots including the write group, test
helpers, control sessions, publication lock and recovery workload.
Checked backup::copy_snapshot, serve and Engine::commit as direct
callers. Backup and initial creation use a default snapshot and sync
directories. Only the elected writer can reuse established slots.
Resolved generic edges against File::open, Error::kind and iterator
methods. Slot::map does not take part in publication. No additional
defect found. Capture 80 shows a fresh live recovery and overlap.

### M39ab5e pre-commit review, 2026-12-28

- Inspected the shared wire path end to end. The unsafe constructor
  relies on every existing writer honoring the lease. The client
  validates the marker, seals and file size before mapping read-only.
  Length checks precede conversion to usize and construction of a
  slice. No safe API can create a connection from an arbitrary slot.
- The higher-ranked callback cannot return a borrowed slice. A scoped
  worker reading it must finish before return. Taking the socket out
  of the client closes it on I/O error, panic or malformed frame.
  Callback return precedes ACK. Even if delivery of the ACK fails,
  references have expired. Losing the server before ACK leaves the
  client's mapping valid. The production server abandons that slot.
- A line may not inject a newline or batch header. A batch always
  sends its byte count and body together through the existing write
  loop. Size errors before send preserve the socket. SQL errors arrive
  inline. A disconnected client cannot retry pending writes.
- The high-water inline vector is resized only for a longer body.
  A short or empty response cannot expose a stale suffix. No client
  payload allocation occurs on the mapped branch. The CLI's raw
  output path still uses no Rust slice over shared memory.
- Inspected the fixture and timing loops. Expected replies come from
  the real ordinary endpoint. Each socket length must match the
  preallocated destination. Both timed loops compare every byte.

### 05e0490 post-commit review, 2026-12-28

- Traced 37 graph roots in src and tests. Inspected callback edges by
  hand. The send closure in exchange invokes the vectored line or batch
  writer and consume invokes the application. Neither calls the server
  Slot::send or Capacity::consume suggested by name resolution.
- Confirmed both length readers use read_length and both mapped paths
  use checked_size and acknowledge. The CLI still writes through a raw
  pointer. The library test verified mapping address equality and no
  inline growth. Returning the slice failed specifically with a lifetime
  error. The documented example compiled against both libraries.
- Reviewed malformed headers, untrusted lengths, exact ACK order and
  outstanding references after process death. The trusted peer contract
  remains essential. No additional correctness defect identified.
  Capture 81 shows the expected broken pipe on a deliberately rejected
  inline payload and the passing recovery test. Binary comparison passed.

### M39ac2o pre-commit trace, 2026-12-28

- The mutation kind selects the emitted call target once. Each leaf
  consumes at most one position. On a rejected row, returning whether
  the cursor still has entries lets the generated loop continue. An
  empty input returns false at the first next. Errors take the signed
  branch before either loop branch. The test hook runs inside the
  existing panic boundary and compiles out of production.
- INSERT from SQL and prepared literal INSERT use exact input lengths,
  so index is valid in the source and in the materialized vector after
  construction. Validate only the prefix before that index. A failure
  prevents publish_inserts. DELETE scans all original rows in order
  and performs retain only after execution succeeds.
- UPDATE acquires positions after checking key proofs. The cursor
  borrows index data until the frame is consumed. matching_row returns
  a view into the immutable original table. Predicates and SET see the
  same input. The short-row guard still runs before assignment writes.
  Validation sees earlier staged candidates, never a partial SET.
  No replacement is applied before the entire statement succeeds.
  Only the applied prefix of undo is replayed on a later failure.
- Inspected the batch and standalone callers, Positions::next and
  size_hint, WriteRules and the generated invocation error path. No new
  unsafe operation, change to the marker protocol or data-dependent
  opcode dispatch.

### c274313 post-commit review, 2026-12-28

Checked 48 bidirectional graph roots across the emitter, mutation
kernels, validation, storage, batch execution and benchmark callers.
Manually resolved the closures selected in compile and the cursor
length edge. The graph suggested Column::len, but Positions implements
ExactSizeIterator and reports remaining indices. Empty input stops at
the first call. A rejected last row terminates without an extra fetch.
An error or panic leaves invoke with a negative result and branches
out before the continuation test. The counter is test-only.

Predicate and SET expressions borrow the original input. Required
column and key checks finish before replacement. Failed staging cannot
publish a prefix, and rollback of a later failure uses only applied
undo entries. DELETE retains surviving rows in order. No new correctness
defect found. I16 remains open for projection timing. The measured
warehouse throughput gap persists. Capture 82 records the live release.

### M39ac2p worker index lifetime, 2026-12-28

- Checked Batch::compile, Worker::compile, the destination and rule queues,
  Partition::take and drop. Strict binding excludes aliases through
  synonyms, foreign references, generic execution and nested queries.
  The generated boundary pops one rule entry before switching groups.
  The first group starts before native entry. The final writable group
  is cleared before returning success or an error to the coordinator.
  Only scoped workers can bypass version checks. Unwinding discards
  the partition. Its cache never enters the caller's store.
- Rechecked lookup_index, probe_group, distinct_numeric_column, the
  direct plan and the update and append paths. Slot changes still
  invalidate key and ordering proofs. Append extends valid buckets,
  promotes a grid or discards an unsupported index. A packed projection
  always expires on a write. No borrowed positions outlive staging.
  Empty weak tokens belong only to the current edit in a normal cache,
  or to the one table in a scoped directory.
- No unsafe alias, new index arithmetic or new publication ordering.
  Arc::make_mut still honors readers, external weak handles, savepoints
  and parent caches. Validation and applied-prefix undo are unchanged.

### 0bba6b3 post-commit review, 2026-12-28

Inspected 49 bidirectional graph roots spanning worker generation,
native execution, storage, rollback, direct reads, regression tests and
the replay. Manually checked the missing Frame::start_group edge to
Lookups::start_group and the graph's spurious Store::new edge for
Weak::new. Only the worker activates the scoped directory. The rule
queue advances at each boundary. Neither an error exit nor partition
publication transfers that directory to the caller. Append still
refreshes empty scoped tokens to extend buckets, while replacements
skip retagging after checking the affected keys. A live observer still
forces copy-on-write. No new correctness defect found. Capture 83
shows the verified release. HISTORY, I16 and the indexed C gap remain
open.

### M39ac2q — constant-coordinate construction, 2026-12-28

- Followed equality binding into lookup_index, Grid::build, Index::group,
  native read and mutation predicates, numeric uniqueness, append and
  version retirement. The two-coordinate candidate path still rejects
  unsupported values. On success both coordinates converted exactly
  to i32. Signed zero normalizes to zero. Subtraction uses i64 before
  checked conversion to usize. Checked area bounds every offset.
- Constant height uses at most one slot per row, matching the old
  primary builder. The signed lower bound becomes the first key for
  both direct and grouped lookups. The direct proof requires every row
  to occupy its own offset in order. Scatter uses validated primary
  coordinates and preserves duplicate order. Neither the relative
  grid origin nor grid-only run ranges can enter a primary index.
- An omitted grid records no fact about future second-key values.
  Index::preserves_key may therefore keep it across a second-key edit.
  A direct append extends only a real arithmetic progression. Other
  appends rehash as before. Full predicates still validate candidates,
  and external snapshots and savepoint rollback retain version handling.
  No new unsafe code, publication change or serialization change.

### 917efd4 post-commit review, 2026-12-28

Traced 48 bidirectional graph roots through Grid, Buckets, lookup
selection, mutation, projection and the replay. Manually resolved the
local slot closure to Grid::position. Checked the
two passes in Buckets::grouped against the exact primary coordinates.
Each offset is within the checked span. Stable reverse scatter and
signed primary lookup preserve source positions. A second-column
edit leaves primary positions usable and the live predicate sees the
new value. Appends still extend a direct progression or promote to
hashed buckets. No new correctness defect. I29 retains the measured
full-grid overhead. Capture 84 shows the measured release.

### M39ac2r — checked grid construction, 2026-12-28

Before compiling, traced the two build variants and the selected
production path. Store lookup supplies the immutable rows and both
column positions. Missing cells or inexact numbers reject the gather.
The empty case has a negative distance. Every retained coordinate
lies between the minima and maxima from these same pairs. Widening to
i64 before subtraction covers the full i32 range. The checked spans
and product bound each computed slot by area minus one. No unchecked
array access, new unsafe block, externally supplied offset or stored
row pointer was introduced.

A height of one retains the signed origin and the stricter primary
span limit. Both its direct scan and grouped fallback use the same
first coordinate. True grids detect exact row order, try consecutive
ranges, then scatter any split runs in reverse to recover source order.
All incoming keys still go through the checked offset path. The test
counter is thread-local and absent from production. The regression
compares every cell with a source-order enumeration and checks both
axes just outside the rectangle, including aliases of valid flat slots.

#### Post-commit review of f26bc5c

Indexed src and tests and traced 51 roots in both directions. Checked
the graph against the source. The local slot closures are unrelated
to RowCtx::slot. Iterator map calls do not invoke the HA slot mapper.
Only Grid::build and Grid::runs reach gathered_position. Both consume
the immutable pairs that defined the bounds. Checked the u32 run end,
the prefix sentinel and reverse scatter offsets against row counts.
The direct and grouped constant-key paths preserve the signed primary
origin. An append to a true grid promotes it to hashed primary buckets.
Key edits invalidate affected positions. Index::group uses the checked
probe path or primary lookup, then the native predicate checks surviving
rows. No new correctness or memory-safety defect identified. Capture
85 shows the measured binary, canonical fixture, grid check, client
timings and recovery evidence. I16 and HISTORY timing remain open.

### M39ac2s — ordering input columns, 2026-12-28

Desk-checked the parser, bindings and generated execution sites before
each build. Alias resolution precedes ORDER BY in SELECT. The later
key parser retains qualified and quoted column names, and a visible
ordinal can never enter the appended portion of a materialized row.
ColumnRef verifies ownership and quoted spelling. The strict binder
maps a projected ordinal or alias through its visible slots only once.
Other keys map directly to table offsets. No index from SQL addresses
the fixed-width output array without a width check. The grouped probe
cache still keys its proof on the live column and direction.

The materialized path retains join columns, reuses selected source
expressions and rejects ungrouped or DISTINCT-only additions. Both
ordinary and window queries apply sort and fetch before truncation.
The set parser leaves the trailing clause at the outer scope, while
parentheses retain independent nested sorts. Substitution copies the
compound limit, offset, percentage and tie flag. The public row helper
still tolerates unknown keys. Native SQL rejects them. Sort and fetch
share a NULL-aware comparison. The borrowed cutoff is dropped before
truncation. No new unsafe operation or raw pointer is required.

#### 08b8e8f post-commit audit

Traced 61 roots. Verified both calls to the order executor directly
where the graph missed method dispatch. Resolved window_projection in
mlir/analytic.rs. Checked direct and bound access, alias binding,
ordered group invalidation, stable NULL ordering, typed row width and
set scope. Capture 86 shows the tested release. The catalog stores Db
including view and routine syntax trees. This contradicts my initial
assumption that changing the public AST fields only affected Rust
callers. A catalog from cab47a5 with a compound view and synonym
failed to decode at generation 5. I31 blocks upgrade qualification.

### M39ac2s1 pre-build desk check, 2026-12-28

Followed persisted Statement fields through both catalog formats,
PL/SQL substitution, native dispatch, HA read classification and
compound lowering. Old tags and fields retain their positions.
Each leaf pushes one result. A successful binary operation consumes
two and produces one. Ordering touches only the current result, and
a failed input or mismatched width exits before the next operation.
No new unsafe access or unbounded input buffer was introduced.
A reader predating QueryTail cannot load a view that stores that new
variant. Upgrade both members before using extended compound paging.

### f7352eb post-commit review, 2026-12-28

Checked 26 graph roots and the actual macro arms and closures. Only
general_rows dispatches to compound::execute. The transaction entry
is Session::execute through tx.apply. A read retains sequence change
tracking. Fetch drains at most the available rows and tests for a
positive limit and a longer result before reading the tie cutoff.
No old tag moved. The stored view and following synonym survived
decode and byte comparison. Both generations read common views
after kills. The new variant requires a compatible reader. No new
defect found. Verified capture 87.

### M39ac2t pre-build desk check, 2026-12-28

Checked the declaration loop, quoted token kind, bounded peek_at,
ident, type and exception declarations, query parsing, native
Compiler::declare and Program::run cleanup, and the CLI trace counter.
The leading form consumes CURSOR once. Short-circuit evaluation keeps
the next token for IS. A name-first declaration still consumes its
keyword after ident. The existing state, persisted routine and
machine-code operations are unchanged. For the kill regression the
primary guard waits for the child, then the next process reopens the
same isolated directory. Each read compares all three rows.

### 75d8f00 post-commit review, 2026-12-28

Inspected capture 88 and 31 graph roots. Confirmed parse_pl_block,
declaration dispatch and peek_at directly. Out-of-range lookahead
returns EOF. Checked the procedural emitter calls and the machine-code
entry, cursor substitution, nested binding restoration and cleanup.
The procedure still stores the existing Cursor declaration. The
process test uses the existing isolated directory, waited child exit,
reconnection deadline, full result strings and generation checks.
No new buffer access or defect found. I32, I33 and I34 remain open.

### M39ac2u pre-build desk check, 2026-12-28

Followed the SQL worker, direct and typed single-query entry points
through Plan::run. The queue borrows the front plan exclusively until
reply_into returns. Rust's VecDeque drain destructor drops the front
in place without shifting later entries. The selected positions still
refer to the current table only. The frame reborrows predicate scratch
and shares immutable offsets and sort keys. MachineCode::run uses a
synchronous call. No borrowed cell or plan reference escapes it. An
early packed count or error returns through the same queue cleanup.
The test records an address only for identity and never dereferences
a saved pointer.

### 27841ef post-commit review, 2026-12-28

Reviewed 35 roots and capture 89. Checked the actual calls in
Plan::reply_into, Worker::compile and execute_select, both projection
loops and PreparedExpr::matches. The parser bounds projection width
through binding. The ordered path uses keys resolved against the
input table and never projects an extra slot. A group borrow ends
before any later write. No reference to a queued entry survives
the synchronous native call. The entry is dropped before recording
the visible range, and failure exits the machine-code path with all
other entries owned by the frame for cleanup. Unwinding a callback
also retains the queue until the caller exits. No new unsafe access
or correctness issue found. I35 and I36 remain open.

### M39ac2v — Pre-build and acceptance checks

The loader bounds all thresholds before scheduling. Quantities below
2,000 hundredths enter bucket 20 without conversion. The remaining
eligible values are 2,000 through 4,999 and therefore map to 21–50.
The prefix total fits in int at 1,000 rows. Each executable runs once
with zero-initialized counters. The New Order barrier closes all
stock writes. Worker zero alone updates the prefix table, and readers
cross the Payment barrier before accessing it. Neither status nor
delivery changes stock. The scan retains the exact comparison.
Counters wrap only the test translation unit. Checked worker IDs,
request positions, phase numbers, sorted thresholds, rejected limits,
fixture mutations, reads and final table comparisons.

### M39ac2v — 74ace02 post-commit

Verified capture 90 against the raw runs and traced 26 roots. The
graph omits the pthread callback edge and partially parses the C
thread-local declaration. Checked the main thread and each worker,
preprocessor wrappers and shell fixture edits directly. No invalid
index or additional write after publication found. The test counter
is atomic, thread-local barrier counts start at zero, and the main
thread does not use the instrumented stock accessor after the start
barrier. A future change to multiple independent runs per process
would need to reset all fixture globals between executions.

### M39ac2w — Native range counts before release

- The binder accepts a numeric equality group and a finite numeric
  range with the column on the left. It prepares two SSE2 tails
  and a prefix site before timed execution. A missing code page still
  routes to the general prepared native projection.
- The shared integer proof preserves signed zero and rejects wide
  integers before conversion. Accepted values and thresholds have
  magnitude below 2^53. The origin is the first integer minus 128.
  Subtracting it, adding one and converting nonnegative offsets
  cannot overflow the signed or unsigned 64-bit bounds. The largest
  permitted group has 131,072 rows, safely below u32 capacity.
- The kernel truncates toward zero then adds one for t greater than
  the truncated value on strict cuts, or greater than or equal for
  inclusive cuts. This yields ceil(t) or floor(t)+1 for both signs.
  The signed lower and unsigned upper clamps precede both loads.
  Prefix 0 is empty. Prefix 256 is the total. Greater comparisons
  subtract a valid prefix from that total. The return through eax
  is zero-extended to i64. Only caller-saved registers are touched.
- The existing key and measure guard protects the one projection
  per index. Changing a key drops the index. Editing another cell,
  appending or rolling back detaches the projection or changes the
  table version. Scoped workers release their group before switching
  tables. A missed build returns to an existing native path without
  exposing another group's data.

### M39ac2w — 55973cf post-commit

Checked 44 graph roots and verified capture 91. The graph flattens
the two inline test modules and treats some generic method names
as unrelated edges. Traced the handwritten bytes, matches! macro,
integer accessor, slot lookup, scan fallback, late build failure,
journal detach and group cleanup directly. The SysV call pins both
the live projection allocation and static RX site. Empty slices
return before pointer use. The two clamps precede all generated
loads, and neither the optional SSE2 path nor scalar path can read
the wrong projection on a miss. The shared integral proof leaves
the original mixed and hashed key rules intact. No new correctness
defect found. The isolated ORDERS and HISTORY timings remain open
under I37 and I36.

### M39ac2x — Pre-build and acceptance review

- Terms::add recognizes only pure conjunctions of supported column
  tests. Slot resolution rejects ROWNUM and unbound names in full
  filters. Partial filters omit unresolved owners before emission.
  Arithmetic, calls and other expressions still use the existing
  native paths. The SQL expression tree is unchanged.
- Compile visits positive NULL tests once, then every other test
  once in the previous order. The two iterator predicates are
  complements. No call moves in the live code, and the machine
  code still branches to the shared exit on failure. The flag
  starts false and only the success callback sets it. The emitter
  copies slots and argument offsets into immutable operands. No
  borrow of the temporary iterators escapes compilation.
- The WHERE result treats UNKNOWN as a rejected row. The comparison
  callbacks have no side effects. NULL, IN with a NULL argument,
  IS NOT NULL, partial schemas, shared kernels with distinct literals,
  missing fields, updates, rollback and stable ties were exercised.
  Test invocation counts use the existing thread-local test hook.
  Neither the count nor a runtime permutation enters the release.

### M39ac2x — 0f2b598 post-commit

Capture 92 and all 39 traced roots checked. The graph overcounts
callers of matches by including unrelated Rust macros. Checked the
real callers in ordered direct reads, resident scans and partial
join filtering against source. The scalar case bypasses this path.
The original owner and slot checks still run before compilation,
including for multiple guards. Missing fields retain NULL behavior.
The native emitter's test of eax routes a failing test to the exit
without invoking later terms, and a negative status retains its
exception. No operand outlives its owning code and there is no
new raw memory access. No new correctness issue found. I38 remains
open for the separate table timings.

### M39ac2y — Pre-commit trace of prepared UPDATE ownership

- In src/sql/batch.rs each emitted UPDATE callback matches one
  pushed binding in statement order, including across table groups.
  Worker::run transfers the queues into its local frame, preserving
  their allocation. Each call holds the mutable front entry and
  disjoint assignment buffer while borrowing the current table's
  rules. The call returns an owned result before the one-entry drain
  and affected-row reply. No borrowed result escapes. If a reply
  fails, partition publication remains false. Unused plans and
  assignments are still owned by the worker frame.
- In src/sql/mutation.rs the standalone UPDATE callback owns its
  binding. Both callers borrow the same range of SET expressions
  established at bind time. Copying a pair of range endpoints does
  not move the expressions. Probe and key checks use the live
  version before holding the position slice. Frame::matching_row
  reborrows the predicate for one call. A missing predicate keeps
  every row. Each SET reads the original values. Replacements are
  applied only after the generated mutation loop returns success.
- DELETE holds its expression locally through scanning. Native errors
  exit before row removal. INSERT keeps an empty predicate. The test
  observes only integer addresses on the same thread. No raw pointer
  is dereferenced, no production instrumentation or unsafe access
  was added, and no reply length, persistence or wire format changed.
- Reproduction on the prior code reached the address assertion
  after all functional checks passed. The revised test passed in
  debug. The measured CLI returned identical expected results for
  all six mutations, including duplicate rejection and rollback.
  No new correctness defect identified. I38–I40 cover remaining
  performance questions.

### M39ac2y — 674e9a9 post-commit review

Reindexed src and tests and traced 47 roots at depth two. The graph
resolved one matches edge to ColumnRef and one run edge to the
parallel helper. Checked the actual PreparedExpr::matches and
MachineCode::run receivers in source, the emitted callback in both
optimized executables, and the direct UPDATE and DELETE dispatch
arms in src/sql/mod.rs. Located Store::replace_rows in store/lookup.rs.
Only completed swaps advance the applied prefix. A failed statement,
reply or sibling worker still unwinds changes in reverse order. No
new lifetime, bounds, rollback or publication defect found. Verified
capture 93 and the deployed local binary against the measured build.
I38–I40 remain open.

### M39ac2z — Pre-commit trace of one-row updates

- Both standalone and batch execution use Update::execute on the
  current table. The exclusive borrow precedes the cardinality test.
  Only a different row can conflict. For zero candidates nothing is
  staged. At one row the only row cannot collide with itself. The
  original checks run from two rows onward, even after an INSERT in
  the same program. No proof crosses a statement or snapshot.
- A key edit still checks the final assigned value and any unassigned
  required columns. A CHECK or an outgoing reference still requires
  the candidate row. Repeated assignments use the original row for
  evaluation and the last value for validation. Only successful
  statements swap cells. A later failure unwinds applied entries in
  reverse order and truncates appended rows before returning tables.
- The two new tests cover row and string identity without reading
  a freed buffer, staged key collisions at one and two workers,
  snapshot rollback, key swaps, NULL, CHECK and foreign-key rejection.
  No new unsafe code or changes to native bounds or storage formats.
  The separate parent-edit defect I41 also reproduces on 674e9a9.

### M39ac2z — 4f85067 post-commit review

Reviewed 52 graph roots and capture 94. Standalone and worker
UPDATEs reach the same live cardinality check. Rechecked generated
candidate dispatch, required fields, distinct numeric index rules,
row and cell swap bounds, statement error handling and reverse undo.
Both tests use real data and the unchanged text pointer is compared
without dereferencing an old address. No new defect found. I41 and
I42 are pre-existing and do not depend on the optimization.

### M39ac3a — Pre-commit trace of reference validation

- The local shell and native PL/SQL SQL callback both use exec_stmt.
  For parent-changing operations, needs_snapshot checks transaction
  ownership and the active catalog. Reads and the strict independent
  batch worker do not stage a catalog. A local candidate shares
  untouched tables and has no file path during native mutation.
  Uniqueness, required values and outgoing FK failures still exit
  before publication. Successful execution attaches the original
  path only after the native callback returns. commit_checked runs
  validation before saving. A rejected candidate cannot change
  live table handles or the session savepoints.
- Explicit local COMMIT and public Store::commit use the same
  validator. Validation failure retains transaction and savepoints.
  The SQL path preserves ORA-02291 versus ORA-01114 for storage
  failures. Public Store callers receive InvalidData for reference
  violations and the original I/O error for storage failures.
- HA creates an externally managed Store per transaction. It still
  performs one final validation before engine.commit. This allows
  temporary parent changes to be repaired in private. The managed
  flag is never persisted or sent to clients. No new native memory
  access or binary storage layout changed.
- Weak indexes refer to old table versions after a candidate swap.
  Lookups match exact versions and stale weak references cannot
  alias a live replacement. Existing file I/O failure semantics
  remain outside replicated crash guarantees. I42 covers standalone
  catalog restoration. I43 covers the measured throughput decline.

### M39ac3a — e69371a post-commit review

Reindexed src and tests and checked 43 graph roots. Traced the two
callers of the native statement dispatcher and checked macro-bound
statement arms manually. The graph treats matches! in needs_snapshot
as a column comparison. The source is a statement-kind guard, with
no expression execution. Both HA and local commit validate before
writing. A detached candidate is never externally visible on failed
validation. Explicit SQL keeps the existing private view, with
independent rollback and repair tests. No new correctness defect
found. Verified the measured release and capture 95. I42 and I43
remain open.

### M39ac3b — standalone catalog and reference binding, pre-commit

- Reproduced I42, a legacy quoted-value split and unsupported version
  acceptance against the old CLI. Two real lifetimes now distinguish
  rejected writes from a successful edit. Confirmed I44 with serialized
  damage, a memory ALTER, empty child and recovered HA member.
- Traced main::run and Server::try_new through Store::load. Database and
  optional transaction are staged separately. Neither replaces the live
  state if the second input fails. Errors carry the file path. Test callers
  now explicitly unwrap the Result. The legacy Server::new convenience
  API panics on a load error. CLI startup propagates it before user seeding.
- The JSON visitor preserves order, rejects duplicate or mismatched table
  names, invalid type codes, flags, wrong widths and trailing data. New
  schemas use existing serde types. A raw column slice borrows its input
  only until decoding. Row encoders borrow values and reject nonfinite
  numbers. Negative zero, subnormal floats and signed limits are tested.
  This reader is structural validation plus reference checks, without a
  complete semantic audit of historical data or a file-size budget.
- Checked statement dispatch through the generated call, detached candidate
  and explicit deferred commit. CREATE TABLE, DROP COLUMN and RENAME COLUMN
  validate declarations before publication. Both edges of a reference must
  bind before a NULL can suppress the row lookup. The explicit target length
  is checked before indexing. An implicit primary key uses declaration order
  or marked inline columns. Missing, repeated and surplus slots reject.
  The parent loop uses checked row access. Reuse ends with the borrowed
  table version and cannot cross a mutation. HA publication already calls
  the shared validator. No HA wire or binary record changed.
- Remaining risk I45. The direct standalone writer has no interrupted-save
  or multi-process guarantee. Trusted catalog input and sufficient RAM
  remain assumptions. Keep recovery instructions directed to HA.

## Goal change (2026-12-28) — SQL/PL/SQL compatibility only

- Owner direction: no `sqlplus` (wire/protocol) compatibility required;
  compatibility is sustained at the SQL and PL/SQL language level.
  Mental trace of the doc set: req requirement 2 and verification line,
  plan M9 row / risk #1 / next-milestones M18, issue I1 (now withdrawn,
  not fixed), handoff summary/blockers/decisions, `docs/DESIGN.md`,
  the exp ledger row 1, and the compatibility-target notes added to
  `oracle-rust-sql-gaps.md` / `oracle-rust-plsql-gaps.md`. Historical
  M9 evidence was left intact (it documents what was solved); only
  status/requirement claims changed. `work/` scratch notes untouched.
- The scope review covers documentation. Verified the current
  requirements, plan and handoff agree on I1 and M18.

### M39ac3b — post-commit review of 4a626ba

Verified capture 96 and 69 graph roots in src and tests. Checked actual
serde trait dispatch and iterator calls against source, as the graph
also links unrelated methods named next and map. The loader publishes
only after both reads. The CLI and listener propagate errors. Reference
positions live only within the table borrow, target indexing follows
width validation and the parent probe uses checked access. The same
resolver reaches the standalone candidate, direct Store commit and
HA Transaction::finish. No change to positional HA schema encoding.
The old CLI and pre-fix memory and HA failures now have passing tests.
I45 remains open for direct standalone writes. Large parent scans and
input memory limits remain follow-up work.

### Standalone publication and NUMA verification

Reviewed the CLI and listener startup paths through Store::load and
local::open. The lock is acquired before parsing. It stays on the
directory descriptor until Store drop. The directory path no longer
changes through a public field. Missing directories are created before
locking and ancestor directories are synced before use.

Autocommit reaches Store::finish_statement, or uses the detached
candidate in checked_write. Both persist through the owning lock.
An explicit commit validates the candidate, writes staging, syncs the
file, replaces the catalog, syncs its directory and then clears the
open transaction. Save refuses publication of an active standalone
transaction. Under an I/O error the process stops after the failed
reply, and embedded SQL returns an error until the store reloads.
Staging is outside the recovery reader. The lock owner removes a
leftover staging file before staging the next publication.

Review limits. On an error after rename, acknowledging either outcome
would be unsound without reloading. The operation returns failure and
the caller checks recovered state. Snapshot serialization remains
whole-catalog. Directory replacement or out-of-band writes violate the
standalone directory ownership assumption. Replica protocol and disk
format in HA are independent of this path.

### Review of eb0e8c7

Inspected capture 97, the publication syscall order, and 23 graph roots.
Checked the listener's fallible seeding, the local shell error path, the
prepared batch storage guard, memory-store behavior, and the detached
reference-check candidate against source. The acknowledgement follows
directory fsync on the verified binary. The two physical-node test still
requires an additional node. All other publication scenarios in the
milestone passed.
