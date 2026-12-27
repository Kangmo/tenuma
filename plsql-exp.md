# PL/SQL experience

## 2026-12-27

* A nested numeric FOR returned zero. Its initialisation fell through to an
  enclosing exit. Explicit jumps now connect each initialisation to its header.
  Check block placement with a nested loop in every numeric control flow test.
* Exactly 100000 iterations previously relied on interpreter replay. A shared
  counter charged terminal checks and all nested loops. Count each loop activation
  independently after its condition succeeds. Surface native errors directly.
* Rust rejected a higher-ranked closure over a constrained associated frame
  type. Apply the bound to concrete frames in the shared operations macro.
  Keep all frame borrow lifetimes intact.
* A nested cursor declaration invalidated the outer cursor. The shared cursor
  map lost the previous value. Save each overwritten binding and restore in
  reverse order at block exit, including during error propagation.
