# Oracle Rust Clone

From-scratch Rust reimplementation of the `oracle` terminal Rust-code inspector.
Built by binary analysis of the verified reference binary (`work/oracle-bin/oracle`,
Oracle v0.1.2, sha256 `0c1a37c3…`), not by copying reference source.

## Layout

- `src/` — the `oracle` binary (see `src/main.rs`)
- `work/` — scratch, captures (`work/shots/`), downloaded reference binary
- `docs/` — design docs (mirrors `oracle-rust-*.md`)

## Build

```bash
cargo build --release
./target/release/oracle /path/to/a/cargo/project
```

## Commit convention

First line = one-line summary; blank line, then `What`, `Why`, `How` sections
(see `~/projs/AGENTS.md`).
