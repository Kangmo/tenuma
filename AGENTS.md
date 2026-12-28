# tenuma project rules (project AGENTS.md)

Standing Larry rules in force for this folder:

1. **Milestone iteration** — plan before coding, commit per milestone, deploy per
   milestone. Resolve blockers first; never idle on a notification.
2. **One active agent at a time** (subagent rule): chain the next only when the
   previous ends; announce activations/pauses/stops in chat.
3. **Owner approval** before installing/executing internet-downloaded binaries; build
   from git clone instead. The downloaded reference binary was explicitly requested
   by Larry, so it is in scope.
4. **Scratch** never under `/tmp` — use `work/` inside this project dir. Never install
   tools into `~/.local/bin`; shared build tools live in `/data/w/bin`.
5. **Do not delegate implementation** to subagents; subagents only for research/audits.
6. **Codebase search** — use `codebase-memory-mcp` when an rg-style search is too big.
7. **Desk-check** the modified code end-to-end before compiling; state it in chat.
8. **Commit discipline** — one milestone per commit; `target/`, `work/shots/` captures,
   `*.rlib`, and downloaded regenerable artifacts are never committed (`.gitignore`).
9. Check the date (KST) before ETAs; never run two heavy build/gate processes at once;
   `pgrep` older ones first.
10. Every source change gets a mental-trace review (all callers/callees) logged in
    `oracle-rust-review.md`; unresolved issues go in `oracle-rust-issues.md` with reproduce/root cause/
    solution/resolved fields. In the parent template, `<subject>` / `ooo` means
    the actual project subject — `tenuma` here (the Cargo package name).
    The existing `oracle-rust-*.md` files are the historical ledger and keep
    their original filenames; new docs use the `tenuma` subject prefix.
    Never use the literal words `subject` or `ooo` as a filename
    prefix; sibling projects do the same (e.g. `rust-gen-req.md`,
    `pdf-to-voice-plan.md`).
11. Author of record: Larry Kim (`github.com/_kangmo`). Language of record: English.

12. **Path hygiene** — always use `$HOME` (e.g. `$HOME/projs/oracle-rust`) for every path.
    Never use raw `/home/...` paths, symlinks to them, or hardcoded home directories in commands,
    scripts, or docs. Check `$HOME` first; if it resolves to the project root, use it directly.
13. Never evaluate the $HOME environment variable itself. Always use the resulting path. Do not use raw /home paths unless they are project-specific data locations.
14. **Human-readable code** (Larry, 2026-12-23) — all C/C++/Rust code must be
    human readable: lines, files, functions and classes must not be too big;
    variables, functions, classes and constant definitions must carry
    meaningful, human-readable names.
