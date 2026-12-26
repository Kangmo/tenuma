# PL/SQL gaps (M12)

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

Compiled (M15): numeric-only anonymous blocks (NUMBER variables,
assignment, IF/ELSIF/ELSE, LOOP/WHILE/FOR incl. REVERSE, EXIT
[WHEN], NULL, DBMS_OUTPUT.PUT_LINE) run as generated x86-64 via
`plsql_mir` + `plsql_codegen`; everything else falls back to the
interpreter. Compiled blocks still diverge from the interpreter in
two cosmetic ways: integral FLOAT values print without decimals
(`55` rather than `55.000000000000000`), and boolean-typed
assignments/PUT_LINE arguments are never compiled (they fall back).

Interpreter-only (compiled path rejects, interpreter still works):

Deferred:

- Packages, package-level state, overloaded routines, and schema-level
  (persistent) routine storage; routines are session-scoped only.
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
