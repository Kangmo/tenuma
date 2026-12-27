# TPC-C benchmark results

Author: Larry Kim

- Storage: volatile in-memory database.
- Engine commit: `e37a137`
- Generation time: 0.021 s
- Load time: 0.076 s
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
| NewOrder | 200 | 200 | 1.366 | 1.386 | 1.258 | 2.168 | 721.74 | 721.74 |
| Payment | 100 | 100 | 0.468 | 0.503 | 0.448 | 0.924 | 1989.19 | 1989.19 |
| OrderStatus | 100 | 100 | 2.297 | 1.733 | 0.707 | 5.000 | 576.92 | 576.92 |
| Delivery | 100 | 100 | 3.591 | 3.754 | 3.035 | 6.165 | 266.35 | 266.35 |
| StockLevel | 100 | 100 | 0.119 | 0.133 | 0.114 | 0.352 | 7530.84 | 7530.84 |

Overall: 600/600 succeeded in 0.889 s — 674.58 txn/s attempted, 674.58 txn/s successful.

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

