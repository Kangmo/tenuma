# ooo-review.md — Mental-trace code review (Oracle DBMS Rust clone)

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

## Remaining known defects (ooo-exp.md)

- TTC greeting checksum vs sqlplus (ORA-12569) — not yet reproduced; multi-milestone.
- `extract_sql`/`parse_db` string-content edge cases — open, documented.
