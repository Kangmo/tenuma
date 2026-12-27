# PL/SQL work history

## 2026-12-27 13:06 KST

Inspected the handoff, I7, gap ledger, existing scalar SQL implementation,
src/sql/plsql.rs, src/plsql_mir.rs, src/plsql_codegen.rs and src/jit_cache.rs.
The request for machine code takes priority over additional Oracle syntax.
Live CLI emitted correct results for reverse FOR, CASE, ZERO_DIVIDE and recursive
functions but no native execution records. The nonnumeric path dispatches each
statement recursively. Reuse the existing RX publisher and SQL runtime and
replace statement dispatch with compiled control flow.

## 2026-12-27 13:14 KST

The baseline failed all three initial native trace assertions. The live numeric
harness also returned 0 for a 500 by 250 nested FOR and 3 for an outer variable
initially set to 37. MIR diagnostics showed the inner loop falling into its
outer exit. Added an explicit header jump, hidden per-loop counters and general
native lowering for shadowed indices. The standalone numeric and emitter probes
passed. The shared emitter uses typed callbacks, catches panics before crossing
the native ABI, validates rel32 branches and holds all operands with the RX mapping.
The original statement walker was removed. Code now emits actual branches for
conditionals, loops, handler tests, returns and nested exits.

The joint debug gate passed 65 library tests and all four original PL/SQL
integration tests. The live CLI traced seven general blocks and a numeric error
for the mixed fixture using a floating divisor. The final scope review exposed a
cursor binding leak. A fifth regression fails against the prior binary. Implemented
restoration on every block exit and handed off the integrated gate and commit.
