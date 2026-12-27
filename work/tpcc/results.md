# TPC-C benchmark results

Author: Larry Kim

- Storage: volatile in-memory database.
- Engine commit: `2f48ffe`
- Generation time: 0.018 s
- Load time: 0.074 s
- Scale: 1 warehouse, 10 districts, 300 customers per district, 1000 items, 200 orders per district, 5 order lines per order.
- Method: single-threaded sequential execution; each transaction timed with `std::time::Instant`. Mix: 200 NewOrder, 100 each of Payment, OrderStatus, Delivery and StockLevel.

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
| NewOrder | 200 | 200 | 1.395 | 1.441 | 1.259 | 2.316 | 694.16 | 694.16 |
| Payment | 100 | 100 | 0.462 | 0.472 | 0.442 | 0.841 | 2119.36 | 2119.36 |
| OrderStatus | 100 | 100 | 2.323 | 1.658 | 0.696 | 3.144 | 603.25 | 603.25 |
| Delivery | 100 | 100 | 3.334 | 3.584 | 2.767 | 6.806 | 279.05 | 279.05 |
| StockLevel | 100 | 100 | 0.119 | 0.132 | 0.114 | 0.334 | 7603.98 | 7603.98 |

Overall: 600/600 succeeded in 0.873 s — 687.61 txn/s attempted, 687.61 txn/s successful.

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

