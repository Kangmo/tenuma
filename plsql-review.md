# PL/SQL execution review

## 2026-12-27 native statement compiler

Reviewed CLI and routine dispatch through numeric MIR and general block lowering,
expression calls, SQL and cursor operations, exits, exception propagation and
cache eviction. Each generated call preserves rbx, uses a 16-byte aligned stack
and pins its immutable closure for the duration of the call. Mutable runtime
data belongs to one invocation. Branch targets patch validated signed relative
offsets before RW memory becomes RX. No cache lock is held during a recursive
call. Executable mappings and serialized keys have a combined 4 MiB budget for
general blocks. Heap storage for captured operands is additional.

The numeric test reproduces the missing inner loop edge, shadowed variable and
iteration boundary defects. Explicit jumps, nested frames and per-activation
guards pass the debug gate. The nested cursor regression found an overwritten
outer cursor, fixed by restoring the previous state after the generated call.
The previous binary confirmed bare RAISE now propagates the original exception.
The parent integration gate owns final cursor verification.

Scope remains Linux x86-64 and the existing parser surface. SQL plans and calls
invoke runtime services, and the general expression path uses the shared scalar
compiler. Package syntax, collection and record features still require their own
milestones. No claim of complete Oracle compatibility.
