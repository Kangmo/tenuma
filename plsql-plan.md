# PL/SQL milestones

## Native execution (N1)

Use the existing Linux x86-64 numeric JIT and RW to RX publisher. Extend execution to
general blocks via compiled conditional jumps, back edges, exception landing pads and
leaf calls. Each cached program owns the immutable operands its instructions address.
Keep per-invocation scopes, cursor state, pending exceptions and loop counters out of
shared code. The expression workstream owns the scalar JIT and routine argument binding.
Test the live CLI and integration harness for branch decisions, errors without replay,
stored calls, SQL and nested exits. Verify generated-code execution counters.

## Gap registry

| Item | Component | Generation | Evidence |
| --- | --- | --- | --- |
| Numeric blocks | EXISTS | HAVE | native status and per-loop counters |
| General statements and handlers | NEW | HAVE | typed calls and native branch tests |
| General expressions | NEW | HAVE | shared scalar compiler |
| Further Oracle syntax | NEW | GAP | oracle-rust-plsql-gaps.md, I7 |
