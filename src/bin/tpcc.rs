// tpcc.rs — TPC-C style benchmark harness for the oracle-rust teaching clone.
//
// Author: Larry Kim
//
// Generates a deterministic, seeded sample of the nine TPC-C tables under
// a volatile Store, loads them with CREATE TABLE plus batched multi-row
// INSERT statements, then runs the five transaction types (NewOrder,
// Payment, OrderStatus, Delivery, StockLevel) as plain SQL statement
// sequences, single-threaded and sequentially, timing each transaction
// with std::time::Instant.
//
// The engine is a teaching clone, so transactions use plain SQL instead
// of stored procedures, transactions are not wrapped in BEGIN/COMMIT
// blocks, and StockLevel counts warehouse stock directly instead of
// applying each district's distribution column. Every adaptation is
// recorded in work/tpcc/results.md together with any exact engine errors.

use oracle_rust::sql::run_sql_with;
use oracle_rust::store::Store;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// Dataset scale (kept modest so load plus transactions finish in ~1 minute).
// ---------------------------------------------------------------------------
const RANDOM_SEED: u64 = 0x5450_4343_2026_1227;
const WAREHOUSE_COUNT: i64 = 1;
const DISTRICT_COUNT: i64 = 10;
const CUSTOMERS_PER_DISTRICT: i64 = 300;
const ITEM_COUNT: i64 = 1000;
const SUPPLIER_COUNT: i64 = 200;
const ORDERS_PER_DISTRICT: i64 = 200;
const ORDER_LINES_PER_ORDER: i64 = 5;
const HISTORY_COUNT: i64 = 1000;
const INSERT_BATCH_SIZE: usize = 1000;
const NEW_ORDER_ITERATIONS: usize = 200;
const OTHER_TRANSACTION_ITERATIONS: usize = 100;

// ---------------------------------------------------------------------------
// Deterministic seeded random generator (SplitMix64, no external crates).
// ---------------------------------------------------------------------------
struct SeededRandomGenerator {
    state: u64,
}

impl SeededRandomGenerator {
    fn new(seed: u64) -> Self {
        SeededRandomGenerator { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.state;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    fn next_integer_in_range(&mut self, minimum: i64, maximum: i64) -> i64 {
        if maximum <= minimum {
            return minimum;
        }
        let span = (maximum - minimum + 1) as u64;
        minimum + (self.next_u64() % span) as i64
    }

    fn next_choice<'choice, Choice>(&mut self, choices: &'choice [Choice]) -> &'choice Choice {
        &choices[(self.next_u64() % choices.len() as u64) as usize]
    }
}

// ---------------------------------------------------------------------------
// Civil-date helpers (Howard Hinnant's algorithms), used to generate dates
// as epoch days and render them as ISO text for DATE literals.
// ---------------------------------------------------------------------------
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let shifted_year = if month <= 2 { year - 1 } else { year };
    let era = shifted_year.div_euclid(400);
    let year_of_era = shifted_year - era * 400;
    let shifted_month = if month > 2 { month - 3 } else { month + 9 } as i64;
    let day_of_year = (153 * shifted_month + 2) / 5 + day as i64 - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146097 + day_of_era - 719468
}

fn civil_from_days(epoch_day: i64) -> (i64, u32, u32) {
    let shifted = epoch_day + 719468;
    let era = shifted.div_euclid(146097);
    let day_of_era = shifted - era * 146097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36524 - day_of_era / 146096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = if month_prime < 10 { month_prime + 3 } else { month_prime - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

fn format_date_from_epoch_day(epoch_day: i64) -> String {
    let (year, month, day) = civil_from_days(epoch_day);
    format!("{:04}-{:02}-{:02}", year, month, day)
}

fn epoch_day_for(year: i64, month: u32, day: u32) -> i64 {
    days_from_civil(year, month, day)
}

fn random_date_text(random: &mut SeededRandomGenerator, start_epoch_day: i64, end_epoch_day: i64) -> String {
    let chosen_epoch_day = random.next_integer_in_range(start_epoch_day, end_epoch_day);
    format_date_from_epoch_day(chosen_epoch_day)
}

// ---------------------------------------------------------------------------
// SQL literal helpers.
// ---------------------------------------------------------------------------
fn sql_string_literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

fn decimal_literal_from_cents(cents: i64) -> String {
    if cents < 0 {
        let absolute_cents = -cents;
        format!("-{}.{:02}", absolute_cents / 100, absolute_cents % 100)
    } else {
        format!("{}.{:02}", cents / 100, cents % 100)
    }
}

fn sql_date_literal(date_text: &str) -> String {
    format!("DATE {}", sql_string_literal(date_text))
}

// ---------------------------------------------------------------------------
// Engine execution helpers.
// ---------------------------------------------------------------------------
struct FailureRecord {
    context: String,
    error: String,
}

fn is_engine_error(output: &str) -> bool {
    output.starts_with("ORA-")
}

fn execute_sql(store: &mut Store, sql: &str, context: &str, failures: &mut Vec<FailureRecord>) -> String {
    let output = run_sql_with(sql, store);
    if is_engine_error(&output) {
        failures.push(FailureRecord { context: context.to_string(), error: output.clone() });
    }
    output
}

/// Parse the first data row of engine output ("N rows selected." header,
/// column header line, then "cell | cell" data lines).
fn parse_first_row_cells(output: &str) -> Option<Vec<String>> {
    let mut lines = output.lines();
    let _row_count_line = lines.next()?;
    let _header_line = lines.next()?;
    let first_data_line = lines.next()?;
    Some(first_data_line.split(" | ").map(|cell| cell.trim().to_string()).collect())
}

fn parse_first_integer(output: &str) -> Option<i64> {
    let first_cell = parse_first_row_cells(output)?.first()?.clone();
    // Plain column projections come back float-formatted (e.g. "65.000..."),
    // because the engine's numeric JIT path returns floats for columns.
    first_cell.parse::<i64>().ok().or_else(|| first_cell.parse::<f64>().ok().map(|value| value as i64))
}

fn parse_integer_cell(cell: &str) -> Option<i64> {
    // Plain column projections come back float-formatted (e.g. "65.000...").
    cell.parse::<i64>().ok().or_else(|| cell.parse::<f64>().ok().map(|value| value as i64))
}

fn parse_first_decimal(output: &str) -> Option<f64> {
    parse_first_row_cells(output)?.first()?.parse::<f64>().ok()
}

/// Insert pre-formatted row tuples in batches; returns rows in good batches.
fn insert_row_tuples(
    store: &mut Store,
    table_name: &str,
    row_tuples: &[String],
    failures: &mut Vec<FailureRecord>,
) -> usize {
    let mut inserted_rows = 0usize;
    for (batch_start, batch_rows) in row_tuples.chunks(INSERT_BATCH_SIZE).enumerate() {
        let sql = format!("INSERT INTO {} VALUES {}", table_name, batch_rows.join(", "));
        let context = format!("load {} batch {}", table_name, batch_start + 1);
        let output = execute_sql(store, &sql, &context, failures);
        if !is_engine_error(&output) {
            inserted_rows += batch_rows.len();
        }
    }
    inserted_rows
}

fn load_table(
    store: &mut Store,
    table_name: &str,
    create_sql: &str,
    row_tuples: &[String],
    failures: &mut Vec<FailureRecord>,
) -> (usize, Duration) {
    let load_started = Instant::now();
    let context = format!("create table {}", table_name);
    execute_sql(store, create_sql, &context, failures);
    let inserted_rows = insert_row_tuples(store, table_name, row_tuples, failures);
    (inserted_rows, load_started.elapsed())
}

// ---------------------------------------------------------------------------
// Dataset generation. Row tuples are formatted SQL values in CREATE TABLE
// column order.
// ---------------------------------------------------------------------------
fn generate_warehouse_rows() -> Vec<String> {
    (1..=WAREHOUSE_COUNT)
        .map(|warehouse_id| {
            format!(
                "({}, {}, {}, {}, {}, {}, {}, {}, {})",
                warehouse_id,
                sql_string_literal("Main Warehouse"),
                sql_string_literal("1000 Depot Road"),
                sql_string_literal("Suite 200"),
                sql_string_literal("Seoul"),
                sql_string_literal("KR"),
                sql_string_literal("12345"),
                decimal_literal_from_cents(8_000),
                decimal_literal_from_cents(10_000_000)
            )
        })
        .collect()
}

fn generate_district_rows() -> Vec<String> {
    let mut rows = Vec::new();
    for district_id in 1..=DISTRICT_COUNT {
        rows.push(format!(
            "({}, 1, {}, {}, {}, {}, {}, {}, {}, {}, {})",
            district_id,
            sql_string_literal(&format!("District {}", district_id)),
            sql_string_literal(&format!("{} District Street", district_id * 100)),
            sql_string_literal(""),
            sql_string_literal("Seoul"),
            sql_string_literal("KR"),
            sql_string_literal("12345"),
            decimal_literal_from_cents(5_000 + district_id * 100),
            decimal_literal_from_cents(1_000_000),
            ORDERS_PER_DISTRICT + 1
        ));
    }
    rows
}

const FIRST_NAMES: &[&str] = &["Alice", "Brian", "Carol", "David", "Emma", "Frank", "Grace", "Henry", "Irene", "James"];
const LAST_NAMES: &[&str] = &["Kim", "Lee", "Park", "Choi", "Jung", "Kang", "Cho", "Yoon", "Shin", "Han"];

fn generate_customer_rows(random: &mut SeededRandomGenerator) -> Vec<String> {
    let mut rows = Vec::new();
    for district_id in 1..=DISTRICT_COUNT {
        for customer_id in 1..=CUSTOMERS_PER_DISTRICT {
            let middle_initial = ((random.next_integer_in_range(65, 90) as u8) as char).to_string();
            let since_date = random_date_text(random, epoch_day_for(1992, 1, 1), epoch_day_for(1993, 12, 31));
            rows.push(format!(
                "({}, {}, 1, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {})",
                customer_id,
                district_id,
                sql_string_literal(random.next_choice(&FIRST_NAMES)),
                sql_string_literal(&middle_initial),
                sql_string_literal(random.next_choice(&LAST_NAMES)),
                sql_string_literal(&format!("{} Customer Street", random.next_integer_in_range(1, 9999))),
                sql_string_literal(""),
                sql_string_literal("Seoul"),
                sql_string_literal("KR"),
                sql_string_literal("12345"),
                sql_string_literal(&format!(
                    "{}-{}-{}-{}",
                    random.next_integer_in_range(10, 99),
                    random.next_integer_in_range(100, 999),
                    random.next_integer_in_range(100, 999),
                    random.next_integer_in_range(1000, 9999)
                )),
                sql_date_literal(&since_date),
                sql_string_literal(random.next_choice(&["GC", "BC"])),
                random.next_integer_in_range(10_000, 100_000),
                decimal_literal_from_cents(random.next_integer_in_range(0, 50)),
                decimal_literal_from_cents(random.next_integer_in_range(-10_000, 10_000)),
                decimal_literal_from_cents(random.next_integer_in_range(0, 100_000)),
                random.next_integer_in_range(0, 20),
                random.next_integer_in_range(0, 20),
                sql_string_literal("customer record")
            ));
        }
    }
    rows
}

fn generate_item_rows(random: &mut SeededRandomGenerator) -> (Vec<String>, Vec<i64>) {
    let mut rows = Vec::new();
    let mut price_cents_by_item = Vec::new();
    for item_id in 1..=ITEM_COUNT {
        let price_cents = random.next_integer_in_range(100, 10_000);
        price_cents_by_item.push(price_cents);
        rows.push(format!(
            "({}, {}, {}, {}, {})",
            item_id,
            random.next_integer_in_range(1, 10_000),
            sql_string_literal(&format!("Item {:04}", item_id)),
            decimal_literal_from_cents(price_cents),
            sql_string_literal("item data")
        ));
    }
    (rows, price_cents_by_item)
}

fn generate_stock_rows(random: &mut SeededRandomGenerator) -> Vec<String> {
    let mut rows = Vec::new();
    for item_id in 1..=ITEM_COUNT {
        let mut distribution_values: Vec<String> = Vec::new();
        for _distribution_index in 0..DISTRICT_COUNT {
            distribution_values.push(random.next_integer_in_range(0, 100).to_string());
        }
        rows.push(format!(
            "({}, 1, {}, {}, 0, 0, 0, {})",
            item_id,
            random.next_integer_in_range(50, 100),
            distribution_values.join(", "),
            sql_string_literal("stock data")
        ));
    }
    rows
}

fn generate_supplier_rows(random: &mut SeededRandomGenerator) -> Vec<String> {
    let mut rows = Vec::new();
    for supplier_key in 1..=SUPPLIER_COUNT {
        rows.push(format!(
            "({}, {}, {}, {}, {}, {}, {})",
            supplier_key,
            sql_string_literal(&format!("Supplier {:03}", supplier_key)),
            sql_string_literal(random.next_choice(&["A", "N"])),
            sql_string_literal(&format!("{} Supplier Road", random.next_integer_in_range(1, 9999))),
            sql_string_literal(&format!(
                "{}-{}-{}-{}",
                random.next_integer_in_range(10, 99),
                random.next_integer_in_range(100, 999),
                random.next_integer_in_range(100, 999),
                random.next_integer_in_range(1000, 9999)
            )),
            decimal_literal_from_cents(random.next_integer_in_range(0, 50)),
            sql_string_literal("supplier comment")
        ));
    }
    rows
}

struct OrderRecord {
    district_id: i64,
    order_id: i64,
    entry_epoch_day: i64,
    delivered: bool,
}

fn generate_order_rows(random: &mut SeededRandomGenerator) -> (Vec<String>, Vec<OrderRecord>) {
    let mut rows = Vec::new();
    let mut order_records = Vec::new();
    for district_id in 1..=DISTRICT_COUNT {
        for order_id in 1..=ORDERS_PER_DISTRICT {
            let delivered = order_id % 5 != 0;
            let carrier_sql = if delivered {
                random.next_integer_in_range(1, 10).to_string()
            } else {
                "NULL".to_string()
            };
            let entry_epoch_day = random.next_integer_in_range(epoch_day_for(1993, 1, 1), epoch_day_for(1993, 12, 31));
            rows.push(format!(
                "({}, {}, 1, {}, {}, {}, {}, 1, {})",
                order_id,
                district_id,
                random.next_integer_in_range(1, CUSTOMERS_PER_DISTRICT),
                sql_date_literal(&format_date_from_epoch_day(entry_epoch_day)),
                carrier_sql,
                ORDER_LINES_PER_ORDER,
                sql_string_literal(if delivered { "D" } else { "O" })
            ));
            order_records.push(OrderRecord { district_id, order_id, entry_epoch_day, delivered });
        }
    }
    (rows, order_records)
}

fn generate_order_line_rows(random: &mut SeededRandomGenerator, order_records: &[OrderRecord], price_cents_by_item: &[i64]) -> Vec<String> {
    let mut rows = Vec::new();
    for order_record in order_records {
        for line_number in 1..=ORDER_LINES_PER_ORDER {
            let item_id = random.next_integer_in_range(1, ITEM_COUNT);
            let quantity = random.next_integer_in_range(1, 10);
            let amount_cents = quantity * price_cents_by_item[(item_id - 1) as usize];
            let delivery_sql = if order_record.delivered {
                sql_date_literal(&format_date_from_epoch_day(
                    order_record.entry_epoch_day + random.next_integer_in_range(5, 20),
                ))
            } else {
                "NULL".to_string()
            };
            rows.push(format!(
                "({}, {}, 1, {}, {}, 1, {}, {}, {}, {})",
                order_record.order_id,
                order_record.district_id,
                line_number,
                item_id,
                quantity,
                decimal_literal_from_cents(amount_cents),
                delivery_sql,
                sql_string_literal("initial order line")
            ));
        }
    }
    rows
}

fn generate_history_rows(random: &mut SeededRandomGenerator) -> Vec<String> {
    let mut rows = Vec::new();
    for _history_index in 0..HISTORY_COUNT {
        let district_id = random.next_integer_in_range(1, DISTRICT_COUNT);
        rows.push(format!(
            "({}, {}, 1, {}, 1, {}, {}, {})",
            random.next_integer_in_range(1, CUSTOMERS_PER_DISTRICT),
            district_id,
            district_id,
            sql_date_literal(&random_date_text(random, epoch_day_for(1993, 1, 1), epoch_day_for(1993, 12, 31))),
            decimal_literal_from_cents(random.next_integer_in_range(100, 500_000)),
            sql_string_literal("initial history entry")
        ));
    }
    rows
}

// ---------------------------------------------------------------------------
// Transaction implementations (plain SQL statement sequences).
// ---------------------------------------------------------------------------
fn run_new_order(
    store: &mut Store,
    random: &mut SeededRandomGenerator,
    failures: &mut Vec<FailureRecord>,
    next_order_id_by_district: &mut [i64; 10],
) -> bool {
    let district_id = random.next_integer_in_range(1, DISTRICT_COUNT);
    let customer_id = random.next_integer_in_range(1, CUSTOMERS_PER_DISTRICT);
    let order_id = next_order_id_by_district[(district_id - 1) as usize];
    let entry_date = random_date_text(random, epoch_day_for(1994, 1, 1), epoch_day_for(1994, 1, 31));

    let mut item_ids: Vec<i64> = Vec::new();
    while item_ids.len() < ORDER_LINES_PER_ORDER as usize {
        let candidate_item_id = random.next_integer_in_range(1, ITEM_COUNT);
        if !item_ids.contains(&candidate_item_id) {
            item_ids.push(candidate_item_id);
        }
    }

    // Stock checks and price lookups happen before any mutation, so a
    // short stock aborts the transaction without partial writes.
    let mut line_quantities: Vec<i64> = Vec::new();
    let mut line_amount_cents: Vec<i64> = Vec::new();
    for item_id in &item_ids {
        let quantity = random.next_integer_in_range(1, 10);
        let stock_sql = format!("SELECT s_quantity FROM STOCK WHERE s_i_id = {} AND s_w_id = 1", item_id);
        let stock_output = execute_sql(store, &stock_sql, "NewOrder stock check", failures);
        if is_engine_error(&stock_output) {
            return false;
        }
        let stock_quantity = match parse_first_integer(&stock_output) {
            Some(stock_quantity) => stock_quantity,
            None => {
                failures.push(FailureRecord {
                    context: "NewOrder stock check returned no row".to_string(),
                    error: stock_output.clone(),
                });
                return false;
            }
        };
        if stock_quantity < quantity {
            return false;
        }
        let price_sql = format!("SELECT i_price FROM ITEM WHERE i_id = {}", item_id);
        let price_output = execute_sql(store, &price_sql, "NewOrder item price lookup", failures);
        if is_engine_error(&price_output) {
            return false;
        }
        let unit_price = match parse_first_decimal(&price_output) {
            Some(unit_price) => unit_price,
            None => return false,
        };
        line_quantities.push(quantity);
        line_amount_cents.push((quantity as f64 * unit_price * 100.0).round() as i64);
    }

    let insert_order_sql = format!(
        "INSERT INTO ORDERS VALUES ({}, {}, 1, {}, {}, NULL, {}, 1, 'O')",
        order_id,
        district_id,
        customer_id,
        sql_date_literal(&entry_date),
        ORDER_LINES_PER_ORDER
    );
    if is_engine_error(&execute_sql(store, &insert_order_sql, "NewOrder insert order", failures)) {
        return false;
    }

    let mut order_line_tuples: Vec<String> = Vec::new();
    for (line_index, item_id) in item_ids.iter().enumerate() {
        order_line_tuples.push(format!(
            "({}, {}, 1, {}, {}, 1, {}, {}, NULL, 'new order line')",
            order_id,
            district_id,
            line_index + 1,
            item_id,
            line_quantities[line_index],
            decimal_literal_from_cents(line_amount_cents[line_index])
        ));
    }
    let insert_lines_sql = format!("INSERT INTO ORDER_LINE VALUES {}", order_line_tuples.join(", "));
    if is_engine_error(&execute_sql(store, &insert_lines_sql, "NewOrder insert order lines", failures)) {
        return false;
    }

    for (line_index, item_id) in item_ids.iter().enumerate() {
        let quantity = line_quantities[line_index];
        let stock_update_sql = format!(
            "UPDATE STOCK SET s_quantity = s_quantity - {}, s_order_cnt = s_order_cnt + 1, s_ytd = s_ytd + {} WHERE s_i_id = {} AND s_w_id = 1",
            quantity, quantity, item_id
        );
        if is_engine_error(&execute_sql(store, &stock_update_sql, "NewOrder stock update", failures)) {
            return false;
        }
    }

    let district_update_sql = format!(
        "UPDATE DISTRICT SET d_next_o_id = d_next_o_id + 1 WHERE d_id = {} AND d_w_id = 1",
        district_id
    );
    if is_engine_error(&execute_sql(store, &district_update_sql, "NewOrder district update", failures)) {
        return false;
    }
    next_order_id_by_district[(district_id - 1) as usize] += 1;
    true
}

fn run_payment(store: &mut Store, random: &mut SeededRandomGenerator, failures: &mut Vec<FailureRecord>) -> bool {
    let district_id = random.next_integer_in_range(1, DISTRICT_COUNT);
    let customer_id = random.next_integer_in_range(1, CUSTOMERS_PER_DISTRICT);
    let amount_cents = random.next_integer_in_range(100, 500_000);
    let amount_literal = decimal_literal_from_cents(amount_cents);
    let payment_date = random_date_text(random, epoch_day_for(1994, 1, 1), epoch_day_for(1994, 1, 31));

    let customer_update_sql = format!(
        "UPDATE CUSTOMER SET c_balance = c_balance - {}, c_ytd_payment = c_ytd_payment + {}, c_payment_cnt = c_payment_cnt + 1 WHERE c_id = {} AND c_d_id = {} AND c_w_id = 1",
        amount_literal, amount_literal, customer_id, district_id
    );
    if is_engine_error(&execute_sql(store, &customer_update_sql, "Payment customer update", failures)) {
        return false;
    }
    let warehouse_update_sql = format!("UPDATE WAREHOUSE SET w_ytd = w_ytd + {} WHERE w_id = 1", amount_literal);
    if is_engine_error(&execute_sql(store, &warehouse_update_sql, "Payment warehouse update", failures)) {
        return false;
    }
    let district_update_sql = format!(
        "UPDATE DISTRICT SET d_ytd = d_ytd + {} WHERE d_id = {} AND d_w_id = 1",
        amount_literal, district_id
    );
    if is_engine_error(&execute_sql(store, &district_update_sql, "Payment district update", failures)) {
        return false;
    }
    let history_insert_sql = format!(
        "INSERT INTO HISTORY VALUES ({}, {}, 1, {}, 1, {}, {}, 'Payment received')",
        customer_id,
        district_id,
        district_id,
        sql_date_literal(&payment_date),
        amount_literal
    );
    !is_engine_error(&execute_sql(store, &history_insert_sql, "Payment history insert", failures))
}

fn run_order_status(store: &mut Store, random: &mut SeededRandomGenerator, failures: &mut Vec<FailureRecord>) -> bool {
    let district_id = random.next_integer_in_range(1, DISTRICT_COUNT);
    let customer_id = random.next_integer_in_range(1, CUSTOMERS_PER_DISTRICT);

    let customer_sql = format!(
        "SELECT c_first, c_last, c_balance FROM CUSTOMER WHERE c_id = {} AND c_d_id = {} AND c_w_id = 1",
        customer_id, district_id
    );
    let customer_output = execute_sql(store, &customer_sql, "OrderStatus customer lookup", failures);
    if is_engine_error(&customer_output) || parse_first_row_cells(&customer_output).is_none() {
        return false;
    }

    let latest_order_sql = format!(
        "SELECT o_id, o_entry_d, o_carrier_id, o_ol_cnt FROM ORDERS WHERE o_c_id = {} AND o_d_id = {} AND o_w_id = 1 ORDER BY o_id DESC FETCH FIRST 1 ROWS ONLY",
        customer_id, district_id
    );
    let latest_order_output = execute_sql(store, &latest_order_sql, "OrderStatus latest order lookup", failures);
    if is_engine_error(&latest_order_output) {
        return false;
    }
    // A customer with no orders yet is a successful OrderStatus in TPC-C.
    let Some(order_cells) = parse_first_row_cells(&latest_order_output) else {
        return true;
    };
    let order_id: i64 = match order_cells.first().and_then(|cell| parse_integer_cell(cell)) {
        Some(order_id) => order_id,
        None => return false,
    };
    let order_lines_sql = format!(
        "SELECT ol_number, ol_i_id, ol_supply_w_id, ol_quantity, ol_amount FROM ORDER_LINE WHERE ol_o_id = {} AND ol_d_id = {} AND ol_w_id = 1 ORDER BY ol_number",
        order_id, district_id
    );
    !is_engine_error(&execute_sql(store, &order_lines_sql, "OrderStatus order lines lookup", failures))
}

fn run_delivery(store: &mut Store, random: &mut SeededRandomGenerator, failures: &mut Vec<FailureRecord>) -> bool {
    let district_id = random.next_integer_in_range(1, DISTRICT_COUNT);
    let carrier_id = random.next_integer_in_range(1, 10);
    let delivery_date = random_date_text(random, epoch_day_for(1994, 1, 1), epoch_day_for(1994, 1, 31));

    let oldest_undelivered_sql = format!(
        "SELECT o_id, o_c_id FROM ORDERS WHERE o_d_id = {} AND o_w_id = 1 AND o_carrier_id IS NULL ORDER BY o_id ASC FETCH FIRST 1 ROWS ONLY",
        district_id
    );
    let oldest_undelivered_output = execute_sql(store, &oldest_undelivered_sql, "Delivery oldest undelivered lookup", failures);
    if is_engine_error(&oldest_undelivered_output) {
        return false;
    }
    let Some(order_cells) = parse_first_row_cells(&oldest_undelivered_output) else {
        return false;
    };
    let order_id: i64 = match order_cells.first().and_then(|cell| parse_integer_cell(cell)) {
        Some(order_id) => order_id,
        None => return false,
    };
    let customer_id: i64 = match order_cells.get(1).and_then(|cell| parse_integer_cell(cell)) {
        Some(customer_id) => customer_id,
        None => return false,
    };

    let order_update_sql = format!(
        "UPDATE ORDERS SET o_carrier_id = {}, o_status = 'D' WHERE o_id = {} AND o_d_id = {} AND o_w_id = 1",
        carrier_id, order_id, district_id
    );
    if is_engine_error(&execute_sql(store, &order_update_sql, "Delivery order update", failures)) {
        return false;
    }
    let lines_update_sql = format!(
        "UPDATE ORDER_LINE SET ol_delivery_d = {} WHERE ol_o_id = {} AND ol_d_id = {} AND ol_w_id = 1",
        sql_date_literal(&delivery_date), order_id, district_id
    );
    if is_engine_error(&execute_sql(store, &lines_update_sql, "Delivery order lines update", failures)) {
        return false;
    }
    let customer_update_sql = format!(
        "UPDATE CUSTOMER SET c_delivery_cnt = c_delivery_cnt + 1 WHERE c_id = {} AND c_d_id = {} AND c_w_id = 1",
        customer_id, district_id
    );
    !is_engine_error(&execute_sql(store, &customer_update_sql, "Delivery customer update", failures))
}

fn run_stock_level(store: &mut Store, random: &mut SeededRandomGenerator, failures: &mut Vec<FailureRecord>) -> bool {
    let district_id = random.next_integer_in_range(1, DISTRICT_COUNT);
    let threshold = random.next_integer_in_range(20, 50);

    let district_sql = format!("SELECT d_id FROM DISTRICT WHERE d_id = {} AND d_w_id = 1", district_id);
    let district_output = execute_sql(store, &district_sql, "StockLevel district lookup", failures);
    if is_engine_error(&district_output) || parse_first_integer(&district_output).is_none() {
        return false;
    }
    let count_sql = format!(
        "SELECT COUNT(*) AS low_stock_count FROM STOCK WHERE s_w_id = 1 AND s_quantity < {}",
        threshold
    );
    let count_output = execute_sql(store, &count_sql, "StockLevel low stock count", failures);
    !is_engine_error(&count_output) && parse_first_integer(&count_output).is_some()
}

// ---------------------------------------------------------------------------
// Timing statistics.
// ---------------------------------------------------------------------------
struct TransactionStatistics {
    transaction_name: String,
    attempts: usize,
    successes: usize,
    durations_millis: Vec<f64>,
}

impl TransactionStatistics {
    fn total_seconds(&self) -> f64 {
        self.durations_millis.iter().sum::<f64>() / 1000.0
    }
    fn throughput(&self) -> f64 {
        if self.total_seconds() > 0.0 {
            self.attempts as f64 / self.total_seconds()
        } else {
            0.0
        }
    }
    fn successful_throughput(&self) -> f64 {
        if self.total_seconds() > 0.0 {
            self.successes as f64 / self.total_seconds()
        } else {
            0.0
        }
    }
}

fn median_value(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut sorted_values = values.to_vec();
    sorted_values.sort_by(|left, right| left.partial_cmp(right).unwrap_or(std::cmp::Ordering::Equal));
    let middle_index = sorted_values.len() / 2;
    if sorted_values.len() % 2 == 1 {
        sorted_values[middle_index]
    } else {
        (sorted_values[middle_index - 1] + sorted_values[middle_index]) / 2.0
    }
}

fn mean_value(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.iter().sum::<f64>() / values.len() as f64
}

fn run_transaction_batch<F>(
    store: &mut Store,
    transaction_name: &str,
    iteration_count: usize,
    mut run_one: F,
) -> TransactionStatistics
where
    F: FnMut(&mut Store) -> bool,
{
    let mut durations_millis = Vec::new();
    let mut successes = 0usize;
    for _iteration_index in 0..iteration_count {
        let started = Instant::now();
        if run_one(store) {
            successes += 1;
        }
        durations_millis.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    let statistics = TransactionStatistics {
        transaction_name: transaction_name.to_string(),
        attempts: iteration_count,
        successes,
        durations_millis,
    };
    println!(
        "{}: {}/{} succeeded, median {:.3} ms, mean {:.3} ms, {:.2} txn/s",
        statistics.transaction_name,
        statistics.successes,
        statistics.attempts,
        median_value(&statistics.durations_millis),
        mean_value(&statistics.durations_millis),
        statistics.throughput()
    );
    statistics
}

fn engine_commit() -> String {
    match Command::new("git").args(["rev-parse", "--short", "HEAD"]).output() {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout).trim().to_string(),
        _ => "unknown".to_string(),
    }
}

fn main() {
    println!("TPC-C harness for oracle-rust (author: Larry Kim)");
    let commit = engine_commit();
    println!("Engine commit: {}", commit);

    let policy = std::env::var("ORACLE_NUMA").unwrap_or_else(|_| "auto".into());
    let placement = oracle_rust::numa::configure(&policy).expect("NUMA placement failed");
    println!("Volatile in-memory store, NUMA {placement}");
    let mut store = Store::memory();
    let mut failures: Vec<FailureRecord> = Vec::new();

    let generation_started = Instant::now();
    let mut random = SeededRandomGenerator::new(RANDOM_SEED);
    let warehouse_rows = generate_warehouse_rows();
    let district_rows = generate_district_rows();
    let customer_rows = generate_customer_rows(&mut random);
    let (item_rows, price_cents_by_item) = generate_item_rows(&mut random);
    let stock_rows = generate_stock_rows(&mut random);
    let supplier_rows = generate_supplier_rows(&mut random);
    let (order_rows, order_records) = generate_order_rows(&mut random);
    let order_line_rows = generate_order_line_rows(&mut random, &order_records, &price_cents_by_item);
    let history_rows = generate_history_rows(&mut random);
    let generation_elapsed = generation_started.elapsed();
    println!(
        "Generated {} warehouse, {} district, {} customer, {} item, {} stock, {} supplier, {} orders, {} order lines, {} history rows in {:.3} s",
        warehouse_rows.len(),
        district_rows.len(),
        customer_rows.len(),
        item_rows.len(),
        stock_rows.len(),
        supplier_rows.len(),
        order_rows.len(),
        order_line_rows.len(),
        history_rows.len(),
        generation_elapsed.as_secs_f64()
    );

    let table_loads: Vec<(&str, &str, Vec<String>)> = vec![
        ("WAREHOUSE", "CREATE TABLE WAREHOUSE (w_id NUMBER PRIMARY KEY, w_name VARCHAR2(25), w_street_1 VARCHAR2(40), w_street_2 VARCHAR2(40), w_city VARCHAR2(20), w_state VARCHAR2(2), w_zip VARCHAR2(9), w_tax DECIMAL(4, 2), w_ytd DECIMAL(12, 2))", warehouse_rows),
        ("DISTRICT", "CREATE TABLE DISTRICT (d_id NUMBER, d_w_id NUMBER, d_name VARCHAR2(25), d_street_1 VARCHAR2(40), d_street_2 VARCHAR2(40), d_city VARCHAR2(20), d_state VARCHAR2(2), d_zip VARCHAR2(9), d_tax DECIMAL(4, 2), d_ytd DECIMAL(12, 2), d_next_o_id NUMBER)", district_rows),
        ("CUSTOMER", "CREATE TABLE CUSTOMER (c_id NUMBER, c_d_id NUMBER, c_w_id NUMBER, c_first VARCHAR2(20), c_middle VARCHAR2(1), c_last VARCHAR2(20), c_street_1 VARCHAR2(40), c_street_2 VARCHAR2(40), c_city VARCHAR2(20), c_state VARCHAR2(2), c_zip VARCHAR2(9), c_phone VARCHAR2(15), c_since DATE, c_credit VARCHAR2(2), c_credit_lim NUMBER, c_discount DECIMAL(4, 2), c_balance DECIMAL(12, 2), c_ytd_payment DECIMAL(12, 2), c_payment_cnt NUMBER, c_delivery_cnt NUMBER, c_data VARCHAR2(40))", customer_rows),
        ("ITEM", "CREATE TABLE ITEM (i_id NUMBER PRIMARY KEY, i_im_id NUMBER, i_name VARCHAR2(25), i_price DECIMAL(12, 2), i_data VARCHAR2(40))", item_rows),
        ("STOCK", "CREATE TABLE STOCK (s_i_id NUMBER, s_w_id NUMBER, s_quantity NUMBER, s_dist_01 NUMBER, s_dist_02 NUMBER, s_dist_03 NUMBER, s_dist_04 NUMBER, s_dist_05 NUMBER, s_dist_06 NUMBER, s_dist_07 NUMBER, s_dist_08 NUMBER, s_dist_09 NUMBER, s_dist_10 NUMBER, s_ytd NUMBER, s_order_cnt NUMBER, s_remote_cnt NUMBER, s_data VARCHAR2(40))", stock_rows),
        ("SUPPLIER", "CREATE TABLE SUPPLIER (supp_key NUMBER PRIMARY KEY, supp_name VARCHAR2(25), supp_status VARCHAR2(1), supp_addr VARCHAR2(40), supp_phone VARCHAR2(15), supp_discount DECIMAL(4, 2), supp_comment VARCHAR2(40))", supplier_rows),
        ("ORDERS", "CREATE TABLE ORDERS (o_id NUMBER, o_d_id NUMBER, o_w_id NUMBER, o_c_id NUMBER, o_entry_d DATE, o_carrier_id NUMBER, o_ol_cnt NUMBER, o_all_local NUMBER, o_status VARCHAR2(1))", order_rows),
        ("ORDER_LINE", "CREATE TABLE ORDER_LINE (ol_o_id NUMBER, ol_d_id NUMBER, ol_w_id NUMBER, ol_number NUMBER, ol_i_id NUMBER, ol_supply_w_id NUMBER, ol_quantity NUMBER, ol_amount DECIMAL(12, 2), ol_delivery_d DATE, ol_comment VARCHAR2(40))", order_line_rows),
        ("HISTORY", "CREATE TABLE HISTORY (h_c_id NUMBER, h_c_d_id NUMBER, h_c_w_id NUMBER, h_d_id NUMBER, h_w_id NUMBER, h_date DATE, h_amount DECIMAL(12, 2), h_data VARCHAR2(40))", history_rows),
    ];

    let mut verified_counts: Vec<(String, Option<i64>)> = Vec::new();
    let mut total_load_elapsed = Duration::from_secs(0);
    for (table_name, create_sql, row_tuples) in &table_loads {
        let (inserted_rows, load_elapsed) = load_table(&mut store, table_name, create_sql, row_tuples, &mut failures);
        println!("Loaded {}: {} rows in {:.3} s", table_name, inserted_rows, load_elapsed.as_secs_f64());
        total_load_elapsed += load_elapsed;
        let count_sql = format!("SELECT COUNT(*) AS row_count FROM {}", table_name);
        let count_output = run_sql_with(&count_sql, &mut store);
        if is_engine_error(&count_output) {
            failures.push(FailureRecord {
                context: format!("verify count {}", table_name),
                error: count_output.clone(),
            });
            verified_counts.push((table_name.to_string(), None));
        } else {
            verified_counts.push((table_name.to_string(), parse_first_integer(&count_output)));
        }
    }
    println!("Total load time: {:.3} s", total_load_elapsed.as_secs_f64());

    // Run the five transaction types sequentially. NewOrder uses a Rust-side
    // mirror of each district's next order id, advanced after each insert.
    let mut next_order_id_by_district: [i64; 10] = [ORDERS_PER_DISTRICT + 1; 10];
    let mut statistics_list: Vec<TransactionStatistics> = Vec::new();

    statistics_list.push(run_transaction_batch(
        &mut store,
        "NewOrder",
        NEW_ORDER_ITERATIONS,
        |store: &mut Store| {
            run_new_order(store, &mut random, &mut failures, &mut next_order_id_by_district)
        },
    ));
    statistics_list.push(run_transaction_batch(
        &mut store,
        "Payment",
        OTHER_TRANSACTION_ITERATIONS,
        |store: &mut Store| run_payment(store, &mut random, &mut failures),
    ));
    statistics_list.push(run_transaction_batch(
        &mut store,
        "OrderStatus",
        OTHER_TRANSACTION_ITERATIONS,
        |store: &mut Store| run_order_status(store, &mut random, &mut failures),
    ));
    statistics_list.push(run_transaction_batch(
        &mut store,
        "Delivery",
        OTHER_TRANSACTION_ITERATIONS,
        |store: &mut Store| run_delivery(store, &mut random, &mut failures),
    ));
    statistics_list.push(run_transaction_batch(
        &mut store,
        "StockLevel",
        OTHER_TRANSACTION_ITERATIONS,
        |store: &mut Store| run_stock_level(store, &mut random, &mut failures),
    ));

    let total_attempts: usize = statistics_list.iter().map(|statistics| statistics.attempts).sum();
    let total_successes: usize = statistics_list.iter().map(|statistics| statistics.successes).sum();
    let total_seconds: f64 = statistics_list.iter().map(|statistics| statistics.total_seconds()).sum();
    let overall_throughput = if total_seconds > 0.0 { total_attempts as f64 / total_seconds } else { 0.0 };
    println!(
        "Overall: {}/{} succeeded, {:.2} txn/s (attempted), {:.2} txn/s (successful)",
        total_successes,
        total_attempts,
        overall_throughput,
        if total_seconds > 0.0 { total_successes as f64 / total_seconds } else { 0.0 }
    );

    write_results_report(
        &commit,
        generation_elapsed,
        total_load_elapsed,
        &verified_counts,
        &statistics_list,
        total_attempts,
        total_successes,
        total_seconds,
        &failures,
    );

    if failures.is_empty() {
        println!("All transactions completed without engine errors.");
    } else {
        println!("{} engine failure(s) recorded; see work/tpcc/results.md", failures.len());
    }
}

fn write_results_report(
    commit: &str,
    generation_elapsed: Duration,
    total_load_elapsed: Duration,
    verified_counts: &[(String, Option<i64>)],
    statistics_list: &[TransactionStatistics],
    total_attempts: usize,
    total_successes: usize,
    total_seconds: f64,
    failures: &[FailureRecord],
) {
    let mut report = String::new();
    report.push_str("# TPC-C benchmark results\n\n");
    report.push_str("Author: Larry Kim\n\n- Storage: volatile in-memory database.\n");
    report.push_str(&format!("- Engine commit: `{}`\n", commit));
    report.push_str(&format!("- Generation time: {:.3} s\n", generation_elapsed.as_secs_f64()));
    report.push_str(&format!("- Load time: {:.3} s\n", total_load_elapsed.as_secs_f64()));
    report.push_str("- Scale: 1 warehouse, 10 districts, 300 customers per district, 1000 items, 200 orders per district, 5 order lines per order.\n");
    report.push_str("- Method: single-threaded sequential execution; each transaction timed with `std::time::Instant`. Mix: 200 NewOrder, 100 each of Payment, OrderStatus, Delivery and StockLevel.\n\n");

    report.push_str("## Dataset sizes (verified with COUNT(*))\n\n");
    report.push_str("| Table | Rows |\n| --- | ---: |\n");
    for (table_name, verified_count) in verified_counts {
        match verified_count {
            Some(count) => report.push_str(&format!("| {} | {} |\n", table_name, count)),
            None => report.push_str(&format!("| {} | unknown (COUNT(*) failed) |\n", table_name)),
        }
    }
    report.push_str("\n");

    report.push_str("## Transaction timings\n\n");
    report.push_str("| Transaction | Attempts | Successes | Median latency (ms) | Mean latency (ms) | Min (ms) | Max (ms) | Throughput (txn/s) | Successful throughput (txn/s) |\n");
    report.push_str("| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |\n");
    for statistics in statistics_list {
        let mut sorted_durations = statistics.durations_millis.clone();
        sorted_durations.sort_by(|left, right| left.partial_cmp(right).unwrap_or(std::cmp::Ordering::Equal));
        report.push_str(&format!(
            "| {} | {} | {} | {:.3} | {:.3} | {:.3} | {:.3} | {:.2} | {:.2} |\n",
            statistics.transaction_name,
            statistics.attempts,
            statistics.successes,
            median_value(&statistics.durations_millis),
            mean_value(&statistics.durations_millis),
            sorted_durations.first().copied().unwrap_or(0.0),
            sorted_durations.last().copied().unwrap_or(0.0),
            statistics.throughput(),
            statistics.successful_throughput()
        ));
    }
    report.push_str(&format!(
        "\nOverall: {}/{} succeeded in {:.3} s — {:.2} txn/s attempted, {:.2} txn/s successful.\n\n",
        total_successes,
        total_attempts,
        total_seconds,
        if total_seconds > 0.0 { total_attempts as f64 / total_seconds } else { 0.0 },
        if total_seconds > 0.0 { total_successes as f64 / total_seconds } else { 0.0 }
    ));

    report.push_str("## Transaction definitions\n\n");
    report.push_str("- NewOrder: stock check and item price lookup per line, then insert the order and its order lines, decrement stock, and advance the district next-order id. Stock checks run before any mutation, so a short stock aborts the transaction.\n");
    report.push_str("- Payment: update the customer balance, payment total and payment count, update warehouse and district year-to-date totals, and insert a HISTORY row.\n");
    report.push_str("- OrderStatus: look up the customer, then the customer's latest order (a customer with no orders is still a success), then that order's order lines.\n");
    report.push_str("- Delivery: take the oldest undelivered order in a district, assign a carrier, stamp its order lines with the delivery date, and increment the customer's delivery count.\n");
    report.push_str("- StockLevel: validate the district, then count stock rows in the warehouse whose quantity is below a random threshold of 20 to 50.\n\n");

    report.push_str("## Adaptations\n\n");
    report.push_str("- Transactions are plain SQL statement sequences through `run_sql_with`, not stored procedures or PL/SQL blocks, and are not wrapped in BEGIN/COMMIT: the clone commits after every DML statement.\n");
    report.push_str("- StockLevel counts `s_quantity < threshold` for the single warehouse instead of subtracting the district's `s_dist_*` column, because the canonical formula needs the district distribution column per item.\n");
    report.push_str("- NewOrder and Payment use a fixed January 1994 transaction window for entry and payment dates instead of the system clock.\n");
    report.push_str("- Tables other than WAREHOUSE, ITEM and SUPPLIER carry no primary-key constraints: the clone validates uniqueness by scanning existing rows on every insert.\n");
    report.push_str("- SUPPLIER is a small standalone reference table (200 rows); the canonical TPC-C schema has no separate supplier table, but the harness specification requires one.\n");
    report.push_str("- Dates are `DATE 'YYYY-MM-DD'` ISO text and money is DECIMAL, matching the engine's text-date and float handling.\n\n");

    report.push_str("## Failures\n\n");
    if failures.is_empty() {
        report.push_str("None. All CREATE TABLE, INSERT, verification and transaction statements completed without `ORA-` errors.\n\n");
    } else {
        for failure in failures {
            report.push_str(&format!("- {}: `{}`\n", failure.context, failure.error));
        }
        report.push('\n');
    }

    let _ = fs::create_dir_all("work/tpcc");
    if let Err(error) = fs::write(Path::new("work/tpcc/results.md"), report) {
        eprintln!("Failed to write work/tpcc/results.md: {}", error);
    } else {
        println!("Wrote work/tpcc/results.md");
    }
}
