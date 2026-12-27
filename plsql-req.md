# Native PL/SQL execution

Run the supported PL/SQL language as generated machine code. Compile conditionals,
loops, exception handlers, nested blocks and stored routines. Keep SQL operations on
the database execution path. Eliminate statement and expression tree interpretation,
including on errors. Preserve the numeric fast path. A JIT failure must be visible
and must never re-run a block that may already have performed DML. Preserve all
existing language tests and track remaining syntax separately in oracle-rust-plsql-gaps.md.
