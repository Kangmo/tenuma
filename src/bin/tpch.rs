// tpch.rs — TPC-H style benchmark harness for the oracle-rust teaching clone.
//
// Author: Larry Kim
//
// Generates a deterministic, seeded sample of the eight TPC-H tables under
// a volatile Store, loads them with CREATE TABLE plus batched multi-row
// INSERT statements, then runs representative queries (Q1, Q5, Q6, Q12,
// Q22) with one warm-up pass and three timed passes per query.
//
// The engine is a teaching clone, so this harness adapts the canonical
// queries to the engine's capabilities instead of changing the engine:
// dates are ISO text (DATE 'YYYY-MM-DD'), money uses DECIMAL literals,
// and fact tables carry no primary-key / foreign-key constraints because
// the clone validates uniqueness and foreign keys by scanning every
// existing row on every insert. Every adaptation is recorded in
// work/tpch/results.md together with any exact engine errors.

use oracle_rust::sql::run_sql_with;
use oracle_rust::store::Store;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

// ---------------------------------------------------------------------------
// Dataset scale (kept modest so load plus queries finish in about a minute).
// ---------------------------------------------------------------------------
const RANDOM_SEED: u64 = 0x5450_4348_2026_1227;
const REGION_COUNT: i64 = 5;
const NATION_COUNT: i64 = 25;
const SUPPLIER_COUNT: i64 = 1000;
const CUSTOMER_COUNT: i64 = 3000;
const PART_COUNT: i64 = 3000;
const PARTSUPP_PER_PART: i64 = 3;
const ORDER_COUNT: i64 = 2000;
const INSERT_BATCH_SIZE: usize = 1000;
const TIMED_RUNS_PER_QUERY: usize = 3;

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

fn make_comment(random: &mut SeededRandomGenerator, vocabulary: &[&str]) -> String {
    let word_count = random.next_integer_in_range(3, 5) as usize;
    let mut words: Vec<&str> = Vec::new();
    for _word_index in 0..word_count {
        words.push(random.next_choice(vocabulary));
    }
    words.join(" ")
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

fn parse_first_cell(output: &str) -> Option<String> {
    // Engine output: "N rows selected." then a header line, then data rows.
    let mut lines = output.lines();
    let _row_count_line = lines.next()?;
    let _header_line = lines.next()?;
    let first_data_line = lines.next()?;
    first_data_line.split(" | ").next().map(|cell| cell.trim().to_string())
}

fn parse_first_integer(output: &str) -> Option<i64> {
    parse_first_cell(output)?.parse::<i64>().ok()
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
        let sql = format!(
            "INSERT INTO {} VALUES {}",
            table_name,
            batch_rows.join(", ")
        );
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
// Dataset generation. Row tuples are formatted SQL values, e.g.
// "(1, 'AFRICA')", in the column order of the matching CREATE TABLE.
// ---------------------------------------------------------------------------
fn generate_region_rows() -> Vec<String> {
    ["AFRICA", "AMERICA", "ASIA", "EUROPE", "MIDDLE EAST"]
        .iter()
        .take(REGION_COUNT as usize)
        .enumerate()
        .map(|(region_index, region_name)| format!("({}, {})", region_index as i64, sql_string_literal(region_name)))
        .collect()
}

fn generate_nation_rows() -> Vec<String> {
    // Region keys are interleaved so every region has five nations.
    let nation_names = [
        "ALGERIA", "ARGENTINA", "BRAZIL", "CANADA", "CHINA", "EGYPT", "ENGLAND",
        "FRANCE", "GERMANY", "INDIA", "IRAN", "IRAQ", "JAPAN", "MEXICO", "MOROCCO",
        "NETHERLANDS", "PERU", "POLAND", "ROMANIA", "RUSSIA", "SAUDI ARABIA",
        "UNITED KINGDOM", "UNITED STATES", "VIETNAM", "TAIWAN",
    ];
    let region_keys: [i64; 25] = [
        0, 1, 1, 1, 2, 0, 3, 3, 3, 2, 4, 4, 2, 1, 0, 3, 1, 3, 3, 4, 4, 3, 1, 2, 2,
    ];
    nation_names
        .iter()
        .enumerate()
        .map(|(nation_index, nation_name)| {
            format!(
                "({}, {}, {})",
                nation_index as i64 + 1,
                sql_string_literal(nation_name),
                region_keys[nation_index]
            )
        })
        .collect()
}

const COMMENT_WORDS: &[&str] = &[
    "standard", "express", "priority", "rush", "bulk", "economy", "fragile",
    "expedited", "regular", "delivered", "packed", "checked", "verified",
];

fn generate_supplier_rows(random: &mut SeededRandomGenerator) -> Vec<String> {
    let mut rows = Vec::new();
    for supplier_key in 1..=SUPPLIER_COUNT {
        let supplier_name = format!("Supplier #{:06}", supplier_key);
        let address = format!("{} {} Street", random.next_integer_in_range(1, 9999), random.next_choice(&["Main", "Oak", "Elm", "Pine", "Cedar"]));
        let phone = format!("{}-{}-{}-{}", random.next_integer_in_range(10, 99), random.next_integer_in_range(100, 999), random.next_integer_in_range(100, 999), random.next_integer_in_range(1000, 9999));
        let account_balance_cents = random.next_integer_in_range(-20_000, 200_000);
        rows.push(format!(
            "({}, {}, {}, {}, {}, {}, {})",
            supplier_key,
            sql_string_literal(&supplier_name),
            sql_string_literal(&address),
            random.next_integer_in_range(1, NATION_COUNT),
            sql_string_literal(&phone),
            decimal_literal_from_cents(account_balance_cents),
            sql_string_literal(&make_comment(random, COMMENT_WORDS))
        ));
    }
    rows
}

fn generate_customer_rows(random: &mut SeededRandomGenerator) -> Vec<String> {
    let market_segments = ["BUILDING", "AUTOMOBILE", "FURNITURE", "MACHINERY", "HOUSEHOLD"];
    let mut rows = Vec::new();
    for customer_key in 1..=CUSTOMER_COUNT {
        let customer_name = format!("Customer #{:06}", customer_key);
        let address = format!("{} {} Avenue", random.next_integer_in_range(1, 9999), random.next_choice(&["First", "Second", "Third", "Fourth", "Fifth"]));
        let country_code = random.next_integer_in_range(10, 99);
        let phone = format!("{}-{}-{}-{}", country_code, random.next_integer_in_range(100, 999), random.next_integer_in_range(100, 999), random.next_integer_in_range(1000, 9999));
        let account_balance_cents = random.next_integer_in_range(-50_000, 150_000);
        rows.push(format!(
            "({}, {}, {}, {}, {}, {}, {}, {})",
            customer_key,
            sql_string_literal(&customer_name),
            sql_string_literal(&address),
            random.next_integer_in_range(1, NATION_COUNT),
            sql_string_literal(&phone),
            decimal_literal_from_cents(account_balance_cents),
            sql_string_literal(random.next_choice(&market_segments)),
            sql_string_literal(&make_comment(random, COMMENT_WORDS))
        ));
    }
    rows
}

fn generate_part_rows(random: &mut SeededRandomGenerator) -> Vec<String> {
    let manufacturers = ["Manufacturer #1", "Manufacturer #2", "Manufacturer #3", "Manufacturer #4", "Manufacturer #5"];
    let part_types = [
        "STANDARD ANODIZED TIN", "PROMO BURNISHED COPPER", "LARGE BRUSHED STEEL",
        "SMALL PLATED BRASS", "MEDIUM POLISHED NICKEL", "ECONOMY SMOOTH ALUMINUM",
    ];
    let containers = ["LG CASE", "SM BOX", "MED BAG", "JUMBO PACK", "WRAP CASE", "SM PKG", "REG CASE"];
    let mut rows = Vec::new();
    for part_key in 1..=PART_COUNT {
        let manufacturer = random.next_choice(&manufacturers);
        let brand_number = random.next_integer_in_range(1, 5);
        let retail_price_cents = random.next_integer_in_range(1_000, 2_000_000);
        rows.push(format!(
            "({}, {}, {}, {}, {}, {}, {}, {}, {})",
            part_key,
            sql_string_literal(&format!("Part #{:06}", part_key)),
            sql_string_literal(manufacturer),
            sql_string_literal(&format!("Brand #{:02}", brand_number)),
            sql_string_literal(random.next_choice(&part_types)),
            random.next_integer_in_range(1, 50),
            sql_string_literal(random.next_choice(&containers)),
            decimal_literal_from_cents(retail_price_cents),
            sql_string_literal(&make_comment(random, COMMENT_WORDS))
        ));
    }
    rows
}

fn generate_part_supp_rows(random: &mut SeededRandomGenerator) -> Vec<String> {
    let mut rows = Vec::new();
    for part_key in 1..=PART_COUNT {
        for supplier_offset in 0..PARTSUPP_PER_PART {
            // Offsets of 0, 1 and 2 modulo the supplier count keep the three
            // suppliers for one part distinct without rejection sampling.
            let supplier_key = ((part_key - 1) * PARTSUPP_PER_PART + supplier_offset) % SUPPLIER_COUNT + 1;
            rows.push(format!(
                "({}, {}, {}, {}, {})",
                part_key,
                supplier_key,
                random.next_integer_in_range(0, 9999),
                decimal_literal_from_cents(random.next_integer_in_range(100, 1_000_000)),
                sql_string_literal(&make_comment(random, COMMENT_WORDS))
            ));
        }
    }
    rows
}

struct OrderRecord {
    order_key: i64,
    order_date_epoch_day: i64,
}

fn generate_order_rows(random: &mut SeededRandomGenerator) -> (Vec<String>, Vec<OrderRecord>) {
    let priorities = ["1-URGENT", "2-HIGH", "3-MEDIUM", "4-NOT SPECIFIED", "5-LOW"];
    let start_epoch_day = epoch_day_for(1990, 1, 1);
    let end_epoch_day = epoch_day_for(1995, 12, 31);
    let mut rows = Vec::new();
    let mut order_records = Vec::new();
    for order_key in 1..=ORDER_COUNT {
        let order_date_epoch_day = random.next_integer_in_range(start_epoch_day, end_epoch_day);
        let order_status = if order_date_epoch_day < epoch_day_for(1994, 1, 1) { "F" } else { "O" };
        rows.push(format!(
            "({}, {}, {}, {}, {}, {}, {}, {}, {})",
            order_key,
            random.next_integer_in_range(1, CUSTOMER_COUNT),
            sql_string_literal(order_status),
            decimal_literal_from_cents(random.next_integer_in_range(10_000, 10_000_000)),
            sql_date_literal(&format_date_from_epoch_day(order_date_epoch_day)),
            sql_string_literal(random.next_choice(&priorities)),
            sql_string_literal(&format!("Clerk #{:02}", random.next_integer_in_range(1, 20))),
            random.next_integer_in_range(0, 20),
            sql_string_literal(&make_comment(random, COMMENT_WORDS))
        ));
        order_records.push(OrderRecord { order_key, order_date_epoch_day });
    }
    (rows, order_records)
}

fn generate_line_item_rows(random: &mut SeededRandomGenerator, order_records: &[OrderRecord]) -> Vec<String> {
    let ship_instructions = ["DELIVER IN PERSON", "COLLECT COD", "NONE", "BULK", "BACK ORDER", "MAIL"];
    let ship_modes = ["AIR", "AIR REG", "AIR CAR", "REG", "RAIL", "SHIP", "TRUCK", "MAIL", "FOB", "RAIL REG"];
    let cutoff_epoch_day = epoch_day_for(1993, 12, 1);
    let mut rows = Vec::new();
    for order_record in order_records {
        let line_count = random.next_integer_in_range(6, 7);
        for line_number in 1..=line_count {
            let ship_date_epoch_day = order_record.order_date_epoch_day + random.next_integer_in_range(10, 60);
            let commit_date_epoch_day = ship_date_epoch_day - random.next_integer_in_range(0, 20);
            let receipt_date_epoch_day = if random.next_integer_in_range(0, 2) == 0 {
                commit_date_epoch_day - random.next_integer_in_range(0, 5)
            } else {
                commit_date_epoch_day + random.next_integer_in_range(0, 20)
            };
            let shipped = ship_date_epoch_day <= cutoff_epoch_day;
            let return_flag = if shipped {
                *random.next_choice(&["A", "N", "R"])
            } else {
                "A"
            };
            let line_status = if shipped { "F" } else { "O" };
            rows.push(format!(
                "({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {}, {})",
                order_record.order_key,
                random.next_integer_in_range(1, PART_COUNT),
                random.next_integer_in_range(1, SUPPLIER_COUNT),
                line_number,
                random.next_integer_in_range(1, 50),
                decimal_literal_from_cents(random.next_integer_in_range(10_000, 5_000_000)),
                decimal_literal_from_cents(random.next_integer_in_range(0, 10)),
                decimal_literal_from_cents(random.next_integer_in_range(0, 8)),
                sql_string_literal(return_flag),
                sql_string_literal(line_status),
                sql_date_literal(&format_date_from_epoch_day(ship_date_epoch_day)),
                sql_date_literal(&format_date_from_epoch_day(commit_date_epoch_day)),
                sql_date_literal(&format_date_from_epoch_day(receipt_date_epoch_day)),
                sql_string_literal(random.next_choice(&ship_instructions)),
                sql_string_literal(random.next_choice(&ship_modes)),
                sql_string_literal(&make_comment(random, COMMENT_WORDS))
            ));
        }
    }
    rows
}

// ---------------------------------------------------------------------------
// Benchmark queries.
// ---------------------------------------------------------------------------
struct BenchmarkQuery {
    query_name: &'static str,
    title: &'static str,
    sql: &'static str,
}

fn benchmark_queries() -> Vec<BenchmarkQuery> {
    vec![
        BenchmarkQuery {
            query_name: "Q1",
            title: "Pricing summary",
            sql: "SELECT l_returnflag, l_linestatus, SUM(l_quantity) AS sum_qty, \
                  SUM(l_extendedprice) AS sum_base_price, \
                  SUM(l_extendedprice * l_discount) AS sum_disc_price, \
                  SUM(l_extendedprice * (1 - l_discount) * (1 + l_tax)) AS sum_charge, \
                  AVG(l_quantity) AS avg_qty, AVG(l_extendedprice) AS avg_price, \
                  AVG(l_discount) AS avg_disc, COUNT(*) AS count_order \
                  FROM LINEITEM WHERE l_shipdate <= DATE '1993-12-01' \
                  GROUP BY l_returnflag, l_linestatus \
                  ORDER BY l_returnflag, l_linestatus",
        },
        BenchmarkQuery {
            query_name: "Q5",
            title: "Local supplier volumes",
            sql: "SELECT n_name, SUM(l_extendedprice * (1 - l_discount)) AS revenue \
                  FROM REGION JOIN NATION USING (regionkey) \
                  JOIN CUSTOMER USING (nationkey) \
                  JOIN ORDERS USING (custkey) \
                  JOIN LINEITEM USING (orderkey) \
                  JOIN SUPPLIER USING (suppkey) \
                  WHERE r_name = 'ASIA' \
                  AND o_orderdate >= DATE '1990-01-01' AND o_orderdate < DATE '1995-01-01' \
                  AND CUSTOMER.nationkey = SUPPLIER.nationkey \
                  GROUP BY n_name ORDER BY revenue DESC",
        },
        BenchmarkQuery {
            query_name: "Q6",
            title: "Revenue",
            sql: "SELECT SUM(l_extendedprice * l_discount) AS revenue FROM LINEITEM \
                  WHERE l_shipdate BETWEEN DATE '1994-01-01' AND DATE '1994-12-31' \
                  AND l_discount BETWEEN 0.05 AND 0.07 AND l_quantity < 24",
        },
        BenchmarkQuery {
            query_name: "Q12",
            title: "Shipping modes",
            sql: "SELECT l_shipmode, \
                  SUM(CASE WHEN l_commitdate < l_shipdate OR l_receiptdate < l_commitdate THEN 1 ELSE 0 END) AS high_priority, \
                  SUM(CASE WHEN NOT (l_commitdate < l_shipdate OR l_receiptdate < l_commitdate) THEN 1 ELSE 0 END) AS low_priority \
                  FROM LINEITEM \
                  WHERE l_shipmode IN ('AIR', 'AIR REG', 'AIR CAR') \
                  AND l_shipdate BETWEEN DATE '1994-01-01' AND DATE '1994-12-31' \
                  GROUP BY l_shipmode ORDER BY l_shipmode",
        },
        BenchmarkQuery {
            query_name: "Q22",
            title: "Volumes by region (phone country code)",
            sql: "SELECT SUBSTR(c_phone, 1, 2) AS country_code, \
                  COUNT(DISTINCT custkey) AS numcust, SUM(c_acctbal) AS totacctbal \
                  FROM CUSTOMER \
                  WHERE c_acctbal > 0 \
                  AND custkey IN (SELECT custkey FROM ORDERS WHERE o_orderdate < DATE '1993-07-01') \
                  GROUP BY SUBSTR(c_phone, 1, 2) ORDER BY country_code",
        },
    ]
}

struct QueryTiming {
    query_name: String,
    title: String,
    sql: String,
    durations_millis: Vec<f64>,
    sample_first_line: String,
    failure_error: Option<String>,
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

fn run_query_once(store: &mut Store, sql: &str) -> (String, f64) {
    let started = Instant::now();
    let output = run_sql_with(sql, store);
    (output, started.elapsed().as_secs_f64() * 1000.0)
}

fn engine_commit() -> String {
    match Command::new("git").args(["rev-parse", "--short", "HEAD"]).output() {
        Ok(output) if output.status.success() => {
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        }
        _ => "unknown".to_string(),
    }
}

fn main() {
    println!("TPC-H harness for oracle-rust (author: Larry Kim)");
    let commit = engine_commit();
    println!("Engine commit: {}", commit);

    let policy = std::env::var("ORACLE_NUMA").unwrap_or_else(|_| "auto".into());
    let placement = oracle_rust::numa::configure(&policy).expect("NUMA placement failed");
    println!("Volatile in-memory store, NUMA {placement}");
    let mut store = Store::memory();
    let mut failures: Vec<FailureRecord> = Vec::new();

    // Generate the deterministic dataset.
    let generation_started = Instant::now();
    let mut random = SeededRandomGenerator::new(RANDOM_SEED);
    let region_rows = generate_region_rows();
    let nation_rows = generate_nation_rows();
    let supplier_rows = generate_supplier_rows(&mut random);
    let customer_rows = generate_customer_rows(&mut random);
    let part_rows = generate_part_rows(&mut random);
    let part_supp_rows = generate_part_supp_rows(&mut random);
    let (order_rows, order_records) = generate_order_rows(&mut random);
    let line_item_rows = generate_line_item_rows(&mut random, &order_records);
    let generation_elapsed = generation_started.elapsed();
    println!(
        "Generated {} region, {} nation, {} supplier, {} customer, {} part, {} partsupp, {} orders, {} lineitem rows in {:.3} s",
        region_rows.len(),
        nation_rows.len(),
        supplier_rows.len(),
        customer_rows.len(),
        part_rows.len(),
        part_supp_rows.len(),
        order_rows.len(),
        line_item_rows.len(),
        generation_elapsed.as_secs_f64()
    );

    // Load the dataset.
    let table_loads: Vec<(&str, &str, Vec<String>)> = vec![
        ("REGION", "CREATE TABLE REGION (regionkey NUMBER PRIMARY KEY, r_name VARCHAR2(25))", region_rows),
        ("NATION", "CREATE TABLE NATION (nationkey NUMBER PRIMARY KEY, n_name VARCHAR2(25), regionkey NUMBER)", nation_rows),
        ("SUPPLIER", "CREATE TABLE SUPPLIER (suppkey NUMBER PRIMARY KEY, s_name VARCHAR2(25), s_address VARCHAR2(40), nationkey NUMBER, s_phone VARCHAR2(15), s_acctbal DECIMAL(12, 2), s_comment VARCHAR2(40))", supplier_rows),
        ("CUSTOMER", "CREATE TABLE CUSTOMER (custkey NUMBER PRIMARY KEY, c_name VARCHAR2(25), c_address VARCHAR2(40), nationkey NUMBER, c_phone VARCHAR2(15), c_acctbal DECIMAL(12, 2), c_mktsegment VARCHAR2(15), c_comment VARCHAR2(40))", customer_rows),
        ("PART", "CREATE TABLE PART (partkey NUMBER PRIMARY KEY, p_name VARCHAR2(25), p_mfgr VARCHAR2(25), p_brand VARCHAR2(15), p_type VARCHAR2(25), p_size NUMBER, p_container VARCHAR2(20), p_retailprice DECIMAL(12, 2), p_comment VARCHAR2(40))", part_rows),
        ("PARTSUPP", "CREATE TABLE PARTSUPP (partkey NUMBER, suppkey NUMBER, ps_availqty NUMBER, ps_supplycost DECIMAL(12, 2), ps_comment VARCHAR2(40))", part_supp_rows),
        ("ORDERS", "CREATE TABLE ORDERS (orderkey NUMBER, custkey NUMBER, o_orderstatus VARCHAR2(1), o_totalprice DECIMAL(12, 2), o_orderdate DATE, o_orderpriority VARCHAR2(15), o_clerk VARCHAR2(15), o_shippriority NUMBER, o_comment VARCHAR2(40))", order_rows),
        ("LINEITEM", "CREATE TABLE LINEITEM (orderkey NUMBER, partkey NUMBER, suppkey NUMBER, l_linenumber NUMBER, l_quantity NUMBER, l_extendedprice DECIMAL(12, 2), l_discount DECIMAL(4, 2), l_tax DECIMAL(4, 2), l_returnflag VARCHAR2(1), l_linestatus VARCHAR2(1), l_shipdate DATE, l_commitdate DATE, l_receiptdate DATE, l_shipinstruct VARCHAR2(25), l_shipmode VARCHAR2(10), l_comment VARCHAR2(40))", line_item_rows),
    ];

    let mut loaded_counts: Vec<(String, usize, f64)> = Vec::new();
    let mut total_load_elapsed = Duration::from_secs(0);
    for (table_name, create_sql, row_tuples) in &table_loads {
        let (inserted_rows, load_elapsed) = load_table(&mut store, table_name, create_sql, row_tuples, &mut failures);
        println!("Loaded {}: {} rows in {:.3} s", table_name, inserted_rows, load_elapsed.as_secs_f64());
        total_load_elapsed += load_elapsed;
        loaded_counts.push((table_name.to_string(), inserted_rows, load_elapsed.as_secs_f64()));
    }
    println!("Total load time: {:.3} s", total_load_elapsed.as_secs_f64());

    // Verify row counts with COUNT(*) queries.
    let mut verified_counts: Vec<(String, Option<i64>)> = Vec::new();
    for (table_name, _inserted_rows, _load_seconds) in &loaded_counts {
        let count_sql = format!("SELECT COUNT(*) AS row_count FROM {}", table_name);
        let output = run_sql_with(&count_sql, &mut store);
        if is_engine_error(&output) {
            failures.push(FailureRecord {
                context: format!("verify count {}", table_name),
                error: output.clone(),
            });
            verified_counts.push((table_name.clone(), None));
        } else {
            verified_counts.push((table_name.clone(), parse_first_integer(&output)));
        }
    }

    // Warm-up pass, then timed runs per query.
    let queries = benchmark_queries();
    println!("Warm-up pass...");
    for query in &queries {
        let (output, _elapsed_millis) = run_query_once(&mut store, query.sql);
        if is_engine_error(&output) {
            failures.push(FailureRecord {
                context: format!("warm-up {}", query.query_name),
                error: output.clone(),
            });
        }
    }

    let mut timings: Vec<QueryTiming> = Vec::new();
    for query in &queries {
        let mut durations_millis = Vec::new();
        let mut sample_first_line = String::new();
        let mut failure_error: Option<String> = None;
        for _timed_run in 0..TIMED_RUNS_PER_QUERY {
            let (output, elapsed_millis) = run_query_once(&mut store, query.sql);
            if durations_millis.is_empty() {
                sample_first_line = output.lines().next().unwrap_or("").to_string();
            }
            if is_engine_error(&output) && failure_error.is_none() {
                failure_error = Some(output.clone());
                failures.push(FailureRecord {
                    context: format!("timed run {}", query.query_name),
                    error: output.clone(),
                });
            }
            durations_millis.push(elapsed_millis);
        }
        println!(
            "{} ({}) median {:.3} ms mean {:.3} ms runs {:?}",
            query.query_name,
            query.title,
            median_value(&durations_millis),
            mean_value(&durations_millis),
            durations_millis
        );
        timings.push(QueryTiming {
            query_name: query.query_name.to_string(),
            title: query.title.to_string(),
            sql: query.sql.to_string(),
            durations_millis,
            sample_first_line,
            failure_error,
        });
    }

    let total_median_millis: f64 = timings.iter().map(|timing| median_value(&timing.durations_millis)).sum();
    println!("Total (sum of medians): {:.3} ms", total_median_millis);

    write_results_report(
        &commit,
        generation_elapsed,
        total_load_elapsed,
        &verified_counts,
        &timings,
        &failures,
    );

    if failures.is_empty() {
        println!("All queries completed without engine errors.");
    } else {
        println!("{} engine failure(s) recorded; see work/tpch/results.md", failures.len());
    }
}

fn write_results_report(
    commit: &str,
    generation_elapsed: Duration,
    total_load_elapsed: Duration,
    verified_counts: &[(String, Option<i64>)],
    timings: &[QueryTiming],
    failures: &[FailureRecord],
) {
    let mut report = String::new();
    report.push_str("# TPC-H benchmark results\n\n");
    report.push_str("Author: Larry Kim\n\n- Storage: volatile in-memory database.\n");
    report.push_str(&format!("- Engine commit: `{}`\n", commit));
    report.push_str(&format!("- Generation time: {:.3} s\n", generation_elapsed.as_secs_f64()));
    report.push_str(&format!("- Load time: {:.3} s\n", total_load_elapsed.as_secs_f64()));
    report.push_str("- Scale: deterministic SplitMix64 seed; modest teaching-clone scale.\n");
    report.push_str("- Method: one warm-up pass, then 3 timed runs per query (`std::time::Instant`).\n\n");

    report.push_str("## Dataset sizes (verified with COUNT(*))\n\n");
    report.push_str("| Table | Rows |\n| --- | ---: |\n");
    for (table_name, verified_count) in verified_counts {
        match verified_count {
            Some(count) => report.push_str(&format!("| {} | {} |\n", table_name, count)),
            None => report.push_str(&format!("| {} | unknown (COUNT(*) failed) |\n", table_name)),
        }
    }
    report.push_str("\n");

    report.push_str("## Query timings\n\n");
    report.push_str("| Query | Description | Median (ms) | Mean (ms) | Min (ms) | Max (ms) | Runs (ms) | Status |\n");
    report.push_str("| --- | --- | ---: | ---: | ---: | ---: | --- | --- |\n");
    for timing in timings {
        let mut sorted_durations = timing.durations_millis.clone();
        sorted_durations.sort_by(|left, right| left.partial_cmp(right).unwrap_or(std::cmp::Ordering::Equal));
        let minimum = sorted_durations.first().copied().unwrap_or(0.0);
        let maximum = sorted_durations.last().copied().unwrap_or(0.0);
        let status = if timing.failure_error.is_some() { "FAILED" } else { "ok" };
        report.push_str(&format!(
            "| {} | {} | {:.3} | {:.3} | {:.3} | {:.3} | {:?} | {} |\n",
            timing.query_name,
            timing.title,
            median_value(&timing.durations_millis),
            mean_value(&timing.durations_millis),
            minimum,
            maximum,
            timing.durations_millis,
            status
        ));
    }
    let total_median: f64 = timings.iter().map(|timing| median_value(&timing.durations_millis)).sum();
    report.push_str(&format!("\nTotal (sum of medians): {:.3} ms\n\n", total_median));

    report.push_str("## Sample first line per query\n\n");
    for timing in timings {
        report.push_str(&format!("- {}: `{}`\n", timing.query_name, timing.sample_first_line));
    }
    report.push('\n');

    report.push_str("## Adaptations\n\n");
    report.push_str("- `NUMBER` maps to integers and `DECIMAL` to floats in this engine, so money and rates are stored as DECIMAL literals with two decimal places and dates as `DATE 'YYYY-MM-DD'` ISO text, which the engine compares lexicographically.\n");
    report.push_str("- Fact tables (PARTSUPP, ORDERS, LINEITEM) carry no primary-key or foreign-key constraints: the clone clones and validates every existing row on each insert, so key enforcement on the large tables would dominate load time. Dimension tables keep primary keys.\n");
    report.push_str("- Q5 drops the PARTSUPP join (the canonical two-column part/supplier match cannot be expressed as one equality join) and instead requires the supplier nation to equal the customer nation, preserving the local-supplier condition through LINEITEM.l_suppkey.\n");
    report.push_str("- Join-key columns share one name across tables (regionkey, nationkey, custkey, orderkey, partkey, suppkey) so Q5 can use single-column `USING` joins: the engine's `ON` joins evaluate a general expression per candidate pair, while `USING` takes a fast equality path. Join order is smallest table first (REGION, NATION, CUSTOMER, ORDERS, LINEITEM, SUPPLIER) because the engine builds nested-loop joins before applying WHERE.\n");
    report.push_str("- Q22 is simplified to customers with a positive balance who have at least one order before 1993-07-01, grouped by the first two phone digits with `COUNT(DISTINCT custkey)` and `SUM(c_acctbal)`, instead of the canonical NOT-IN anti-join over orders.\n");
    report.push_str("- Q12 uses the engine's searched CASE inside SUM for the high-priority / low-priority split; Q1 uses the engine's arithmetic inside aggregates.\n");
    report.push_str("- No CTEs, window functions or PL/SQL are used in the benchmark queries; the harness is plain SQL through `run_sql_with`.\n\n");

    report.push_str("## Failures\n\n");
    if failures.is_empty() {
        report.push_str("None. All CREATE TABLE, INSERT, warm-up and timed queries completed without `ORA-` errors.\n\n");
    } else {
        for failure in failures {
            report.push_str(&format!("- {}: `{}`\n", failure.context, failure.error));
        }
        report.push('\n');
    }

    report.push_str("## Queries run\n\n");
    for timing in timings {
        report.push_str(&format!("### {} — {}\n\n```sql\n{}\n```\n\n", timing.query_name, timing.title, timing.sql));
    }

    let _ = fs::create_dir_all("work/tpch");
    if let Err(error) = fs::write(Path::new("work/tpch/results.md"), report) {
        eprintln!("Failed to write work/tpch/results.md: {}", error);
    } else {
        println!("Wrote work/tpch/results.md");
    }
}
