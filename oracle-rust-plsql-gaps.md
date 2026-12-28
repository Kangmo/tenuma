# PL/SQL coverage through M39ac2t

**Compatibility target (2026-12-28 goal change):** PL/SQL language
compatibility — this audit is the acceptance ledger. Wire/`sqlplus`
compatibility is out of scope.

Implemented in M12: anonymous blocks, typed declarations
(`:=`, `DEFAULT`, `CONSTANT`, `NOT NULL` accepted), assignment,
`SELECT ... INTO`, `IF`/`ELSIF`/`ELSE`, `LOOP`, `WHILE`, `FOR` (incl.
`REVERSE`), `EXIT [WHEN]`, `NULL`, `COMMIT`/`ROLLBACK`, `RAISE`,
`DBMS_OUTPUT.PUT_LINE`, stored procedures and functions (`IN`, `OUT`,
`IN OUT`, defaults, `CALL`, calls from blocks and from expressions),
basic cursors (`OPEN`/`FETCH`/`CLOSE`, `%ISOPEN`/`%FOUND`/`%NOTFOUND`/
`%ROWCOUNT`), user-declared exceptions and handlers (`NO_DATA_FOUND`,
`TOO_MANY_ROWS`, `ZERO_DIVIDE`, `OTHERS`), `RETURN`, nested blocks
with shadowing, and `SQL%ROWCOUNT`/`SQL%FOUND` after DML.

The numeric JIT uses unboxed arithmetic. The general native JIT covers
text, boolean and nullable expressions, conditional control flow, nested
scopes, SQL, cursors, exceptions and routines. Both target x86-64. A
runtime error returns a status or transfers to an exception handler.
The numeric path can print an integral floating-point value without
fractional digits. The HA snapshots include stored routine definitions.

Explicit cursors accept `CURSOR q IS SELECT ...` and the earlier
`q CURSOR IS SELECT ...` syntax. Both feed the same native cursor
operations. The declaration works in nested blocks and stored routines.
The [procedure recovery test](tests/failover.rs) commits one cursor
update, kills the process during another and checks the restored state.

Deferred:

- Bare procedure calls without parentheses and quoted scalar variable
  lookup. See [I32 and I33](oracle-rust-issues.md#i32--procedure-calls-without-parentheses-m39ac2t).

- Packages, package-level state and overloaded routines.
- `%TYPE` / `%ROWTYPE`, records, collections, `TYPE ... TABLE`,
  `VARRAY`, and record assignment.
- Parameterized cursors, `FOR ... IN` cursor loops, `BULK COLLECT`,
  `FETCH ... BULK COLLECT`, and cursor variables (`REF CURSOR`).
- Named parameter notation (`name => expr`), positional defaults
  beyond the simple form, and pipelined functions.
- `GOTO` / labels, `<<label>>` blocks, `LOCK`, `PRAGMA` (incl.
  `EXCEPTION_INIT`, `AUTONOMOUS_TRANSACTION`), and dynamic SQL
  (`EXECUTE IMMEDIATE`).
- `RAISE_APPLICATION_ERROR`, `SQLCODE` / `SQLERRM`, and
  `WHEN VALUE_ERROR` / `WHEN OTHERS` with `SQLCODE` inspection;
  unhandled user exceptions map to ORA-06510 only.
- Compound and `WITH` queries inside `SELECT INTO` (single-SELECT
  form only); plain `SELECT` in a block prints its result instead
  of raising the Oracle error.
- Type checking of assignments, parameter types, `NOT NULL`
  enforcement on variables, and `CONSTANT` is enforced on assignment
  only at runtime.
- Overload resolution by argument type and function calls from plain
  SQL (`SELECT myfunc(...) FROM DUAL`) rely on the thread-local
  routine-name registry; a fresh thread that never created the
  routine in that thread will still parse the call as ORA-00904.
- `FOR` loop bounds must be numeric; expression bounds other than
  a single numeric value, and `EXIT` outside a loop, are handled
  leniently.
