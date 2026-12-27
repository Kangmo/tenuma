# TPC-H benchmark results

Author: Larry Kim

- Storage: volatile in-memory database.
- Engine commit: `e37a137`
- Generation time: 0.047 s
- Load time: 0.163 s
- Scale: deterministic SplitMix64 seed; modest teaching-clone scale.
- Method: one warm-up pass, then 3 timed runs per query (`std::time::Instant`).

## Dataset sizes (verified with COUNT(*))

| Table | Rows |
| --- | ---: |
| REGION | 5 |
| NATION | 25 |
| SUPPLIER | 1000 |
| CUSTOMER | 3000 |
| PART | 3000 |
| PARTSUPP | 9000 |
| ORDERS | 2000 |
| LINEITEM | 13027 |

## Query timings

| Query | Description | Median (ms) | Mean (ms) | Min (ms) | Max (ms) | Runs (ms) | Status |
| --- | --- | ---: | ---: | ---: | ---: | --- | --- |
| Q1 | Pricing summary | 41.964 | 43.062 | 41.502 | 45.720 | [41.501816, 41.96394, 45.720262] | ok |
| Q5 | Local supplier volumes | 56.246 | 56.233 | 56.007 | 56.447 | [56.006768, 56.245996, 56.446588999999996] | ok |
| Q6 | Revenue | 6.655 | 6.662 | 6.611 | 6.719 | [6.718541, 6.6113409999999995, 6.654857] | ok |
| Q12 | Shipping modes | 9.350 | 9.339 | 9.297 | 9.371 | [9.296777, 9.350152000000001, 9.371333] | ok |
| Q22 | Volumes by region (phone country code) | 32.709 | 33.165 | 32.182 | 34.603 | [32.182053, 32.708985000000006, 34.603493] | ok |

Total (sum of medians): 146.924 ms

## Sample first line per query

- Q1: `3 rows selected.`
- Q5: `5 rows selected.`
- Q6: `1 rows selected.`
- Q12: `3 rows selected.`
- Q22: `90 rows selected.`

## Adaptations

- `NUMBER` maps to integers and `DECIMAL` to floats in this engine, so money and rates are stored as DECIMAL literals with two decimal places and dates as `DATE 'YYYY-MM-DD'` ISO text, which the engine compares lexicographically.
- Fact tables (PARTSUPP, ORDERS, LINEITEM) carry no primary-key or foreign-key constraints: uniqueness checks still scan existing keys. Dimension tables keep primary keys.
- Q5 drops the PARTSUPP join (the canonical two-column part/supplier match cannot be expressed as one equality join) and instead requires the supplier nation to equal the customer nation, preserving the local-supplier condition through LINEITEM.l_suppkey.
- Join-key columns share one name across tables (regionkey, nationkey, custkey, orderkey, partkey, suppkey) so Q5 can use single-column `USING` joins: compatible equality keys use ordered hash buckets. Join order is smallest table first (REGION, NATION, CUSTOMER, ORDERS, LINEITEM, SUPPLIER) because joins are materialized before WHERE.
- Q22 is simplified to customers with a positive balance who have at least one order before 1993-07-01, grouped by the first two phone digits with `COUNT(DISTINCT custkey)` and `SUM(c_acctbal)`, instead of the canonical NOT-IN anti-join over orders.
- Q12 uses the engine's searched CASE inside SUM for the high-priority / low-priority split; Q1 uses the engine's arithmetic inside aggregates.
- No CTEs, window functions or PL/SQL are used in the benchmark queries; the harness is plain SQL through `run_sql_with`.

## Failures

None. All CREATE TABLE, INSERT, warm-up and timed queries completed without `ORA-` errors.

## Queries run

### Q1 — Pricing summary

```sql
SELECT l_returnflag, l_linestatus, SUM(l_quantity) AS sum_qty, SUM(l_extendedprice) AS sum_base_price, SUM(l_extendedprice * l_discount) AS sum_disc_price, SUM(l_extendedprice * (1 - l_discount) * (1 + l_tax)) AS sum_charge, AVG(l_quantity) AS avg_qty, AVG(l_extendedprice) AS avg_price, AVG(l_discount) AS avg_disc, COUNT(*) AS count_order FROM LINEITEM WHERE l_shipdate <= DATE '1993-12-01' GROUP BY l_returnflag, l_linestatus ORDER BY l_returnflag, l_linestatus
```

### Q5 — Local supplier volumes

```sql
SELECT n_name, SUM(l_extendedprice * (1 - l_discount)) AS revenue FROM REGION JOIN NATION USING (regionkey) JOIN CUSTOMER USING (nationkey) JOIN ORDERS USING (custkey) JOIN LINEITEM USING (orderkey) JOIN SUPPLIER USING (suppkey) WHERE r_name = 'ASIA' AND o_orderdate >= DATE '1990-01-01' AND o_orderdate < DATE '1995-01-01' AND CUSTOMER.nationkey = SUPPLIER.nationkey GROUP BY n_name ORDER BY revenue DESC
```

### Q6 — Revenue

```sql
SELECT SUM(l_extendedprice * l_discount) AS revenue FROM LINEITEM WHERE l_shipdate BETWEEN DATE '1994-01-01' AND DATE '1994-12-31' AND l_discount BETWEEN 0.05 AND 0.07 AND l_quantity < 24
```

### Q12 — Shipping modes

```sql
SELECT l_shipmode, SUM(CASE WHEN l_commitdate < l_shipdate OR l_receiptdate < l_commitdate THEN 1 ELSE 0 END) AS high_priority, SUM(CASE WHEN NOT (l_commitdate < l_shipdate OR l_receiptdate < l_commitdate) THEN 1 ELSE 0 END) AS low_priority FROM LINEITEM WHERE l_shipmode IN ('AIR', 'AIR REG', 'AIR CAR') AND l_shipdate BETWEEN DATE '1994-01-01' AND DATE '1994-12-31' GROUP BY l_shipmode ORDER BY l_shipmode
```

### Q22 — Volumes by region (phone country code)

```sql
SELECT SUBSTR(c_phone, 1, 2) AS country_code, COUNT(DISTINCT custkey) AS numcust, SUM(c_acctbal) AS totacctbal FROM CUSTOMER WHERE c_acctbal > 0 AND custkey IN (SELECT custkey FROM ORDERS WHERE o_orderdate < DATE '1993-07-01') GROUP BY SUBSTR(c_phone, 1, 2) ORDER BY country_code
```

