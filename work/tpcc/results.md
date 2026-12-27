# TPC-C benchmark results

Author: Larry Kim

- Storage: volatile in-memory database.
- Engine commit: `383fc65` (the measured working tree committed after verification)
- Generation time: 0.017 s
- Load time: 0.069 s
- Scale: 1 warehouse, 10 districts, 300 customers per district, 1000 items, 200 orders per district, 5 order lines per order.
- Method: single-threaded sequential execution; each transaction timed with `std::time::Instant`. Mix: 200 NewOrder, 100 each of Payment, OrderStatus, Delivery and StockLevel.

## Paired release comparison

The detailed report below uses run 2, which had the median overall result for the redesigned executor. Both release binaries used identical inputs and one thread pinned to CPU 2 on node 0. Five pairs alternated the starting binary. The metric is mixed transactions per second. These adapted workloads measure volatile SQL execution and exclude HA commit costs.

| Executor | Run 1 | Run 2 | Run 3 | Run 4 | Run 5 | Median |
|---|---:|---:|---:|---:|---:|---:|
| Previous (`e37a137`) | 786.43 | 795.80 | 762.31 | 782.22 | 705.54 | 782.22 |
| Resident redesign (`383fc65`) | 7639.64 | 7386.00 | 7515.20 | 7379.65 | 6940.87 | 7386.00 |

All nine final table bodies matched byte for byte in the separate correctness run.

## Dataset sizes (verified with COUNT(*))

| Table | Rows |
| --- | ---: |
| WAREHOUSE | 1 |
| DISTRICT | 10 |
| CUSTOMER | 3000 |
| ITEM | 1000 |
| STOCK | 1000 |
| SUPPLIER | 200 |
| ORDERS | 2000 |
| ORDER_LINE | 10000 |
| HISTORY | 1000 |

## Transaction timings

| Transaction | Attempts | Successes | Median latency (ms) | Mean latency (ms) | Min (ms) | Max (ms) | Throughput (txn/s) | Successful throughput (txn/s) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| NewOrder | 200 | 200 | 0.247 | 0.247 | 0.148 | 0.679 | 4047.99 | 4047.99 |
| Payment | 100 | 100 | 0.083 | 0.087 | 0.068 | 0.375 | 11483.94 | 11483.94 |
| OrderStatus | 100 | 100 | 0.091 | 0.090 | 0.044 | 0.750 | 11088.26 | 11088.26 |
| Delivery | 100 | 100 | 0.083 | 0.084 | 0.057 | 0.259 | 11837.36 | 11837.36 |
| StockLevel | 100 | 100 | 0.049 | 0.057 | 0.046 | 0.209 | 17688.61 | 17688.61 |

Overall: 600/600 succeeded in 0.081 s — 7386.00 txn/s attempted, 7386.00 txn/s successful.

## Transaction definitions

- NewOrder: stock check and item price lookup per line, then insert the order and its order lines, decrement stock, and advance the district next-order id. Stock checks run before any mutation, so a short stock aborts the transaction.
- Payment: update the customer balance, payment total and payment count, update warehouse and district year-to-date totals, and insert a HISTORY row.
- OrderStatus: look up the customer, then the customer's latest order (a customer with no orders is still a success), then that order's order lines.
- Delivery: take the oldest undelivered order in a district, assign a carrier, stamp its order lines with the delivery date, and increment the customer's delivery count.
- StockLevel: validate the district, then count stock rows in the warehouse whose quantity is below a random threshold of 20 to 50.

## Adaptations

- Transactions are plain SQL statement sequences through `run_sql_with`, not stored procedures or PL/SQL blocks, and are not wrapped in BEGIN/COMMIT: the clone commits after every DML statement.
- StockLevel counts `s_quantity < threshold` for the single warehouse instead of subtracting the district's `s_dist_*` column, because the canonical formula needs the district distribution column per item.
- NewOrder and Payment use a fixed January 1994 transaction window for entry and payment dates instead of the system clock.
- Tables other than WAREHOUSE, ITEM and SUPPLIER carry no primary-key constraints: the clone validates uniqueness by scanning existing rows on every insert.
- SUPPLIER is a small standalone reference table (200 rows); the canonical TPC-C schema has no separate supplier table, but the harness specification requires one.
- Dates are `DATE 'YYYY-MM-DD'` ISO text and money is DECIMAL, matching the engine's text-date and float handling.

## Failures

None. All CREATE TABLE, INSERT, verification and transaction statements completed without `ORA-` errors.

