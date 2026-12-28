# Oracle Rust TPC-H SF1 validation

December 28, 2026 · Oracle Rust release build `581ca82`

All 22 TPC-H queries generated with the kit’s validation parameters were attempted. **Zero of 22 produced a validated answer.** There are no valid per-query throughput values. The baseline returned 11 SQL errors, 10 allocation failures under the configured limit and one timeout. Nine date or substring syntax retries and five Appendix B variants produced no additional validated answers.

## Data and execution

- Built DBGEN and QGEN with Clang `-O3 -march=native -mtune=native -flto=full` from the pinned mirror. Its package directory is labeled 3.0.1, while both tools identify as 3.0.0 build 0. Used the kit’s flat Q6 template because the mirror omits its duplicate under `queries/`. [Pinned generator source](https://github.com/duckdb/duckdb-tpch/tree/0743d9b3e8b07eb2fef77888776fc8ee97db1137/tpch_tools_3.0.1)
- Ran `dbgen -s 1` and loaded 8,661,245 rows from all eight generated tables into a volatile Oracle Rust catalog. LINEITEM contained 6,001,215 rows. The loader used the kit DDL and Oracle Rust’s current numeric storage, including binary floating point for decimal columns.
- Generated the baseline with `qgen -d -s 1`. Removed generator comments and applied its row-limit directives as `LIMIT` for Q2, Q3, Q10, Q18 and Q21. Executed all three Q15 statements as one query invocation.
- Used the release library’s normal text SQL entry point on CPU 44 of an AMD Threadripper 3990X. Isolated queries in sequential worker processes with an 18 GiB virtual address-space cap and an 18-second first-result deadline. The cap applies to the address space, including the resident catalog, and does not report peak physical RAM.
- Compared ordered results with the kit’s SF1 answers using its published validation tolerances. A successful comparison would trigger five warmed repetitions. The rate would be the reciprocal of median elapsed seconds and include parsing, execution and text formatting. No query reached timing. [TPC-H specification, §§2.1.3.5 and 2.3](https://www.tpc.org/tpc_documents_current_versions/pdf/tpc-h_v3.0.1.pdf)

## Outcomes by query

| Query | Business question | Generated SQL | Date or substring syntax | Appendix B variant A | Validated queries/s |
|---|---|---|---|---|---:|
| Q1 | Pricing summary | ORA-00911 | — | — | — |
| Q2 | Minimum cost supplier | Allocation failure | — | — | — |
| Q3 | Shipping priority | Allocation failure | — | — | — |
| Q4 | Order priority checking | ORA-00911 | Incorrect answer | — | — |
| Q5 | Local supplier volume | ORA-00911 | Allocation failure | — | — |
| Q6 | Forecasting revenue change | ORA-00911 | Incorrect answer | — | — |
| Q7 | Volume shipping | Allocation failure | — | — | — |
| Q8 | National market share | Allocation failure | — | Allocation failure | — |
| Q9 | Product type profit | Allocation failure | — | — | — |
| Q10 | Returned items | ORA-00911 | Allocation failure | — | — |
| Q11 | Important stock identification | Allocation failure | — | — | — |
| Q12 | Shipping modes and order priority | ORA-00911 | Allocation failure | Allocation failure | — |
| Q13 | Customer distribution | ORA-00911 | — | ORA-00911 | — |
| Q14 | Promotion effect | ORA-00911 | 18 s timeout | Allocation failure | — |
| Q15 | Top supplier | ORA-00911 | ORA-00911 | Allocation failure | — |
| Q16 | Parts and supplier relationship | Allocation failure | — | — | — |
| Q17 | Small-quantity order revenue | Allocation failure | — | — | — |
| Q18 | Large volume customer | 18 s timeout | — | — | — |
| Q19 | Discounted revenue | Allocation failure | — | — | — |
| Q20 | Potential part promotion | ORA-00911 | Incorrect answer | — | — |
| Q21 | Suppliers who kept orders waiting | Allocation failure | — | — | — |
| Q22 | Global sales opportunity | ORA-00904 | Incorrect answer | — | — |

A dash means the follow-up was inapplicable or no verified rate was available. Allocation failures terminated the worker with status 134 and an allocation error. The Q18 baseline exceeded the first-result deadline.

The syntax retries used `ADD_MONTHS` for first-of-month year or month offsets and `SUBSTR` for the Q22 phone prefix. The same equivalent date and substring syntax was applied where applicable to the five official Appendix B variants. [TPC-H specification, §2.2.3.3 and Appendix B](https://www.tpc.org/tpc_documents_current_versions/pdf/tpc-h_v3.0.1.pdf)

## Incorrect answers

- **Q4** returned zero rows. The kit expects five.
- **Q6** returned 75,207,768.19. The kit expects 123,141,078.23. A three-row reproduction showed that the computed inclusive discount bound dropped 0.07. An independent integer-cents check over the generated LINEITEM data matched the kit amount and reproduced Oracle Rust’s amount when excluding the 0.07 bucket.
- **Q20** returned zero rows. The kit expects 186.
- **Q22** returned 2,675 customers in the first row. The kit expects 888.

## Scope and local evidence

This was a read-only SF1 qualification run with default validation parameters. It did not include refresh functions, concurrent streams, or the official power and throughput tests. Comparison with official TPC Benchmark Results is invalid.

The local evidence is under `work/resident/tpch-sf1/`. See `engine.commit`, `release.sha256`, `counts`, the three `measured.tsv` files, their matching `native.log` files, and `q06-probe.log` and `q06-exact.log` for the Q6 diagnostic.

## Memory sizing follow-up

The 1.10 GB DBGEN input occupied **4.85 GiB of RSS** after loading all
eight tables in one process. An 8 GiB virtual address-space cap held the
catalog and completed the Q6 scan with equivalent date syntax. Q6 still
gave its known incorrect answer. Two independently loaded catalogs of
this size account for about 9.7 GiB of RSS before query work.

The full suite has no measured successful memory budget. With the same
18-second deadline, Q3, Q8 and Q18 all timed out under a 28 GiB cap.
Q3 then hit an allocation failure at 28 GiB when the deadline was extended to 36 seconds.

| Address-space cap | First-result deadline | Probe | Peak observed RSS | Outcome |
|---:|---:|---|---:|---|
| 8 GiB | — | Loaded catalog | 4.85 GiB | Loaded |
| 8 GiB | 36 s | Q6 | 4.85 GiB | Incorrect answer |
| 18 GiB | 18 s | Q3 | 17.98 GiB | Allocation failure |
| 18 GiB | 18 s | Q8 | 17.67 GiB | Allocation failure |
| 18 GiB | 18 s | Q18 | 17.51 GiB | Timeout |
| 28 GiB | 18 s | Q3 | 27.39 GiB | Timeout |
| 28 GiB | 18 s | Q8 | 27.76 GiB | Timeout |
| 28 GiB | 18 s | Q18 | 17.87 GiB | Timeout |
| 28 GiB | 36 s | Q3 | 27.89 GiB | Allocation failure |

The follow-up used the same release library, resident data and pinned
CPU as qualification. RSS came from the highest sampled Linux
`VmHWM`, polled about every 40 ms during the isolated query worker.
The address-space cap covers the loaded catalog and allocations.
The worker inherits catalog pages through copy-on-write. Its RSS can
include pages shared with the loader.

The parser represents comma-separated sources as cross joins, while
the executor's early WHERE filter requires explicit inner joins.
Q3 therefore starts with 150,000 CUSTOMER rows × 1,500,000 ORDERS rows
and appends candidate rows to the intermediate vector before the
WHERE join predicates are applied. That first intermediate can attempt
225 billion row combinations. Extracting the equality predicates for
hash joins and applying selective filters before materialization are
prerequisites for a useful SF1 sizing figure.

See `memory-profile/memory.tsv` and `memory-profile-confirmation/memory.tsv`
under the local evidence directory, with `native.log` in each cap's
subdirectory.
