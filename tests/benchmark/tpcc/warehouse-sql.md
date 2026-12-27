# SQL in the prepared warehouse comparison

Each of the two frozen traces contains 600 requests. Trace A executes 4,851 SQL statements and trace B executes 4,852. The additional statement in B reads the lines of a matching order. This is a local TPC-C-style workload. The SQL below shows the first occurrence of each shape in trace A, with its actual literals. The examples include writes and come from different requests. Use the full trace for replay.

The native worker uses prepared UPDATEs in place for **[5–9](#sql-5)** and **[15–17](#sql-15)**. These eight statements account for 1,800 executions per trace.

The pending-order optimization covers **[SQL 14](#sql-14)**. The range-count optimization covers **[SQL 19](#sql-19)**. The earlier sorting work covers **12, 13 and 14**. The separate smaller-reply test omits only the first selected column in those three statements. The timed Clang comparison keeps all output columns.

| # | Operation | SQL | Trace A | Trace B |
|---:|---|---|---:|---:|
| 1 | New Order | [Read stock quantity](#sql-1) | 1,000 | 1,000 |
| 2 | New Order | [Read item price](#sql-2) | 1,000 | 1,000 |
| 3 | New Order | [Insert the order](#sql-3) | 200 | 200 |
| 4 | New Order | [Insert all five order lines](#sql-4) | 200 | 200 |
| 5 | New Order | [Adjust stock quantity and counters](#sql-5) | 1,000 | 1,000 |
| 6 | New Order | [Advance the district order number](#sql-6) | 200 | 200 |
| 7 | Payment | [Apply the customer payment](#sql-7) | 100 | 100 |
| 8 | Payment | [Increase warehouse year-to-date payments](#sql-8) | 100 | 100 |
| 9 | Payment | [Increase district year-to-date payments](#sql-9) | 100 | 100 |
| 10 | Payment | [Append payment history](#sql-10) | 100 | 100 |
| 11 | Order Status | [Read the customer](#sql-11) | 100 | 100 |
| 12 | Order Status | [Find the latest order](#sql-12) | 100 | 100 |
| 13 | Order Status | [Read its lines in line-number order](#sql-13) | 51 | 52 |
| 14 | Delivery | [Find the oldest undelivered order](#sql-14) | 100 | 100 |
| 15 | Delivery | [Assign the carrier](#sql-15) | 100 | 100 |
| 16 | Delivery | [Record delivery dates](#sql-16) | 100 | 100 |
| 17 | Delivery | [Increment the customer delivery count](#sql-17) | 100 | 100 |
| 18 | Stock Level | [Read the district](#sql-18) | 100 | 100 |
| 19 | Stock Level | [Count low-stock items](#sql-19) | 100 | 100 |
| | **Total** | | **4,851** | **4,852** |

## New Order

### SQL 1

Read stock quantity.

```sql
SELECT s_quantity
FROM STOCK
WHERE s_i_id = 497 AND s_w_id = 1;
```

### SQL 2

Read item price.

```sql
SELECT i_price
FROM ITEM
WHERE i_id = 497;
```

### SQL 3

Insert the order.

```sql
INSERT INTO ORDERS
VALUES (201, 4, 1, 194, DATE '1994-01-11', NULL, 5, 1, 'O');
```

### SQL 4

Insert all five order lines.

```sql
INSERT INTO ORDER_LINE
VALUES (201, 4, 1, 1, 497, 1, 7, 86.73, NULL, 'new order line'),
       (201, 4, 1, 2, 617, 1, 5, 369.55, NULL, 'new order line'),
       (201, 4, 1, 3, 24, 1, 8, 288.24, NULL, 'new order line'),
       (201, 4, 1, 4, 648, 1, 6, 445.32, NULL, 'new order line'),
       (201, 4, 1, 5, 660, 1, 5, 482.95, NULL, 'new order line');
```

### SQL 5

Adjust stock quantity and counters.

```sql
UPDATE STOCK
SET s_quantity = s_quantity - 7, s_order_cnt = s_order_cnt + 1, s_ytd = s_ytd + 7
WHERE s_i_id = 497 AND s_w_id = 1;
```

### SQL 6

Advance the district order number.

```sql
UPDATE DISTRICT
SET d_next_o_id = d_next_o_id + 1
WHERE d_id = 4 AND d_w_id = 1;
```

## Payment

### SQL 7

Apply the customer payment.

```sql
UPDATE CUSTOMER
SET c_balance = c_balance - 3757.55, c_ytd_payment = c_ytd_payment + 3757.55, c_payment_cnt = c_payment_cnt + 1
WHERE c_id = 86 AND c_d_id = 5 AND c_w_id = 1;
```

### SQL 8

Increase warehouse year-to-date payments.

```sql
UPDATE WAREHOUSE
SET w_ytd = w_ytd + 3757.55
WHERE w_id = 1;
```

### SQL 9

Increase district year-to-date payments.

```sql
UPDATE DISTRICT
SET d_ytd = d_ytd + 3757.55
WHERE d_id = 5 AND d_w_id = 1;
```

### SQL 10

Append payment history.

```sql
INSERT INTO HISTORY
VALUES (86, 5, 1, 5, 1, DATE '1994-01-24', 3757.55, 'Payment received');
```

## Order Status

### SQL 11

Read the customer.

```sql
SELECT c_first, c_last, c_balance
FROM CUSTOMER
WHERE c_id = 92 AND c_d_id = 2 AND c_w_id = 1;
```

### SQL 12

Find the latest order.

```sql
SELECT o_id, o_entry_d, o_carrier_id, o_ol_cnt
FROM ORDERS
WHERE o_c_id = 92 AND o_d_id = 2 AND o_w_id = 1
ORDER BY o_id DESC
FETCH FIRST 1 ROWS ONLY;
```

### SQL 13

Read its lines in line-number order.

```sql
SELECT ol_number, ol_i_id, ol_supply_w_id, ol_quantity, ol_amount
FROM ORDER_LINE
WHERE ol_o_id = 92 AND ol_d_id = 7 AND ol_w_id = 1
ORDER BY ol_number;
```

## Delivery

### SQL 14

Find the oldest undelivered order. For this pure conjunction the JIT
tests the carrier for NULL before comparing district and warehouse.
The SQL text and result order stay unchanged. See the [measured
predicate calls and table timings](../../../oracle-rust-benchmarks.md#pending-order-null-guards-2026-12-28).

```sql
SELECT o_id, o_c_id
FROM ORDERS
WHERE o_d_id = 1 AND o_w_id = 1 AND o_carrier_id IS NULL
ORDER BY o_id ASC
FETCH FIRST 1 ROWS ONLY;
```

### SQL 15

Assign the carrier.

```sql
UPDATE ORDERS
SET o_carrier_id = 8, o_status = 'D'
WHERE o_id = 5 AND o_d_id = 1 AND o_w_id = 1;
```

### SQL 16

Record delivery dates.

```sql
UPDATE ORDER_LINE
SET ol_delivery_d = DATE '1994-01-11'
WHERE ol_o_id = 5 AND ol_d_id = 1 AND ol_w_id = 1;
```

### SQL 17

Increment the customer delivery count.

```sql
UPDATE CUSTOMER
SET c_delivery_cnt = c_delivery_cnt + 1
WHERE c_id = 14 AND c_d_id = 1 AND c_w_id = 1;
```

## Stock Level

### SQL 18

Read the district.

```sql
SELECT d_id
FROM DISTRICT
WHERE d_id = 6 AND d_w_id = 1;
```

### SQL 19

Count low-stock items. Both traces issue 100 of these counts after the
last stock update. The prepared SQL kernel uses cumulative counts for
compact integer groups. It discards the index on a write. The indexed
Clang control builds its counts after the New Order barrier. The scan
control still reads all quantities. See the [prepared timing and full
warehouse results](../../../oracle-rust-benchmarks.md#native-sql-range-counts-2026-12-28).

```sql
SELECT COUNT(*) AS low_stock_count
FROM STOCK
WHERE s_w_id = 1 AND s_quantity < 43;
```
