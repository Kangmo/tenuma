# Resident database throughput

## Same-host control, 2026-12-27

These are local, adapted SQL workloads. None qualify as audited TPC results.
The measured oracle-rust SQL engine is 383fc65, before mandatory native execution.
The rates include SQL parsing, execution and result formatting. They exclude loading,
index creation and verification. Neither database had to make a durable commit.

| Engine | Mixed operations/s, median of 5 | Five-query time, median of 5 |
|---|---:|---:|
| oracle-rust, volatile store | 7,087 | 8.562 ms |
| SQLite 3.46.1, :memory:, same DDL | 2,642 | 20.883 ms |
| SQLite 3.46.1, :memory:, eight additional indexes | 15,954 | unmeasured |

The tuned control completed 2.25 times as many mixed operations per second as
oracle-rust. The latter builds lazy lookups. Comparing only the declared primary
keys would hide the effect of index selection. Results include the cost of the
SQLite text adapter. They do not isolate storage-engine performance.

- One thread pinned to logical CPU 2 of an AMD Threadripper 3990X. Each process
  starts with an empty database. Engine order reverses on alternate rounds.
- Use the seeds, DDL, order, timing and generators in [tpcc.rs](src/bin/tpcc.rs)
  and [tpch.rs](src/bin/tpch.rs). The local probe uses the same Rust drivers,
  linked with the release library and the host SQLite C library. Its only SQL
  translations remove DATE from ISO string literals and use LIMIT 1 for FETCH
  FIRST 1 ROWS ONLY. It uses sqlite3_exec, one call per statement, with a
  callback formatting all result rows as delimited text. No prepared bindings.
- One warehouse. Each run completed 200 NewOrder operations plus 100 each of
  Payment, OrderStatus, Delivery and StockLevel. These are sequences of
  autocommit statements. All runs succeeded on 600 of 600 operations.
- The analytical data has 13,027 line items. Sum the warm medians of the five
  adapted queries Q1, Q5, Q6, Q12 and Q22 within each run.
- After timing, compare the nine final tables and the five query outputs in
  result order, ignoring headers and comparing numeric fields with relative
  tolerance 1e-11 or absolute tolerance 1e-9. All comparisons passed, including
  the nine tables from the additional-index runs.
- Additional SQLite indexes cover STOCK(s_i_id,s_w_id), STOCK(s_w_id,s_quantity),
  CUSTOMER(c_id,c_d_id,c_w_id), DISTRICT(d_id,d_w_id),
  ORDERS(o_c_id,o_d_id,o_w_id,o_id), ORDERS(o_d_id,o_w_id,o_carrier_id,o_id),
  ORDERS(o_id,o_d_id,o_w_id) and ORDER_LINE(ol_o_id,ol_d_id,ol_w_id).

| Run | Rust ops/s | SQLite ops/s | Indexed SQLite ops/s | Rust ms | SQLite ms |
|---|---:|---:|---:|---:|---:|
| 1 | 7083.73 | 2642.33 | 15954.17 | 8.823 | 21.200 |
| 2 | 7061.15 | 2625.38 | 15812.60 | 8.467 | 21.224 |
| 3 | 7086.54 | 2690.97 | 16257.09 | 8.556 | 20.821 |
| 4 | 7231.60 | 2630.02 | 15794.30 | 8.562 | 20.883 |
| 5 | 7212.07 | 2708.18 | 16150.88 | 8.718 | 20.865 |

## Published vendor results

| Source | Published measurement | What was measured |
|---|---:|---|
| [Oracle TimesTen XE](https://blogs.oracle.com/timesten/how-fast-is-timesten-xe) | 7.8 million transactions/s | TPTBM telecom mix, 80% reads, 64 connections, two AMD EPYC processors. Oracle also reports 45 million read-only lookups/s at 192 connections. |
| [Volt Active Data](https://www.voltactivedata.com/blog/2018/11/benchmarking-voltdb-on-the-cloud/) | Over 3 million transactions/s | Simulated 5G charging workload, 27 Google Cloud database servers and a separate client fleet. |
| [SingleStore](https://www.singlestore.com/blog/tpc-benchmarking-results/) | 123,346 tpmC | Vendor-derived TPC-C, 10,000 warehouses and 256 vCPUs, columnar Universal Storage. Its 10 TB analytical test reports 22.83 seconds for the median cold query. |
| [Exasol 2025.2.1](https://tpc.org/tpch/results/tpch_result_detail5.asp?id=126062301&lang=&version=3) | 5,489,326 QphH@1,000GB | Audited TPC-H composite score, one Dell PowerEdge R7715 with AMD EPYC 9845. |

A vendor ranking would require identical workloads, concurrency, data scale and
durability. [TPC-C counts qualifying New-Order completions](https://tpc.org/tpcc/faq5.asp)
in its specified transaction mix. Multiplying local mixed operations/s by 60 does
not produce tpmC. The five warm latencies also cannot yield TPC-H QphH.
