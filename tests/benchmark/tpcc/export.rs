// Instrument a private copy only. The original driver owns the dataset,
// PRNG draws, transaction logic and statement formatting.
#[path = "../instrument.rs"]
mod instrument;
use instrument::replace;

fn main() {
    let mut driver = include_str!("../../../src/bin/tpcc.rs").to_owned();
    if let Some(raw) = std::env::var_os("TPCC_SEED") {
        let value = raw.to_str().expect("TPCC_SEED must be hexadecimal");
        let seed = u64::from_str_radix(value, 16).expect("invalid hexadecimal TPCC_SEED");
        replace(
            &mut driver,
            "const RANDOM_SEED: u64 = 0x5450_4343_2026_1227;",
            &format!("const RANDOM_SEED: u64 = {seed};"),
        );
    }
    for (anchor, extra) in [
        (
            "// Run the five transaction types sequentially.",
            "trace::start(&store);",
        ),
        (
            "durations_millis.push(started.elapsed().as_secs_f64() * 1000.0);",
            "trace::end_transaction();",
        ),
        (
            "let total_attempts: usize = statistics_list.iter()",
            "trace::finish(&store);",
        ),
        (
            "let insert_order_sql = format!(",
            r#"
            let mut order = format!("N {district_id} {customer_id} s{entry_date}");
            for (item, qty) in item_ids.iter().zip(&line_quantities) {
                order.push_str(&format!(" {item} {qty}"));
            }
            trace::request(order);"#,
        ),
        (
            "let warehouse_update_sql = format!(",
            r#"trace::request(format!("P {district_id} {customer_id} {amount_cents} s{payment_date}"));"#,
        ),
        (
            "let customer_sql = format!(",
            r#"trace::request(format!("S {district_id} {customer_id}"));"#,
        ),
        (
            "let oldest_undelivered_sql = format!(",
            r#"trace::request(format!("D {district_id} {carrier_id} s{delivery_date}"));"#,
        ),
        (
            "let district_sql = format!(",
            r#"trace::request(format!("L {district_id} {threshold}"));"#,
        ),
    ] {
        replace(&mut driver, anchor, &format!("{extra}\n{anchor}"));
    }
    let call = "let output = run_sql_with(sql, store);";
    replace(
        &mut driver,
        call,
        &format!("{call} trace::statement(sql, &output);"),
    );
    driver.push_str("\nmod canonical {\n");
    driver.push_str(include_str!("canonical.rs"));
    driver.push_str("\n}\nmod trace {\n");
    driver.push_str(include_str!("trace.rs"));
    driver.push_str("\n}\n");
    std::fs::write(std::env::args().nth(1).unwrap(), driver).unwrap();
}
