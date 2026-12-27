//! Standalone optional comparison. Build instructions in oracle-rust-benchmarks.md.
use std::fs;
use std::path::Path;
use std::process::Command;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_changed_or_missing_cells() {
        assert!(same_rows(
            "1 | abc\n2 | NULL",
            "1.00000000000001 | abc\n2 | NULL"
        ));
        assert!(!same_rows("1 | abc", "1 | def"));
        assert!(!same_rows("1 | abc", "1"));
        assert!(!same_rows("1 | abc\n2 | NULL", "1 | abc"));
        assert!(!same_rows("1 | abc", "1.001 | abc"));
    }
}

fn same_rows(a: &str, b: &str) -> bool {
    fn equal(x: &str, y: &str) -> bool {
        if x == y {
            return true;
        }
        match (x.parse::<f64>(), y.parse::<f64>()) {
            (Ok(x), Ok(y)) if x.is_finite() && y.is_finite() => {
                (x - y).abs() <= 1e-9_f64.max(1e-11 * x.abs().max(y.abs()))
            }
            _ => false,
        }
    }
    a.lines().count() == b.lines().count()
        && a.lines().zip(b.lines()).all(|(x, y)| {
            x.split(" | ").count() == y.split(" | ").count()
                && x.split(" | ").zip(y.split(" | ")).all(|(x, y)| equal(x, y))
        })
}

fn verify(dir: &Path, engine: &str) {
    let mut checked = 0;
    for entry in fs::read_dir(dir.join(engine)).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|x| x.to_str()) != Some("out") {
            continue;
        }
        let original =
            fs::read_to_string(dir.join("oracle").join(path.file_name().unwrap())).unwrap();
        let control = fs::read_to_string(&path).unwrap();
        assert!(original.contains("rows selected.") && control.contains("rows selected."));
        assert_eq!(original.lines().next(), control.lines().next());
        // Headers differ in case. Compare every result row in order.
        let data = |s: &str| s.lines().skip(2).collect::<Vec<_>>().join("\n");
        assert!(
            same_rows(&data(&original), &data(&control)),
            "mismatch in {}",
            path.display()
        );
        checked += 1;
    }
    assert_eq!(checked, if engine == "indexed" { 9 } else { 14 });
}

// Inject only the transport, optional indexes and untimed verification.
// Fail closed if upstream edits invalidate an instrumentation location.
fn replace(source: &mut String, anchor: &str, replacement: &str) {
    assert_eq!(
        source.matches(anchor).count(),
        1,
        "driver changed at {anchor}"
    );
    *source = source.replace(anchor, replacement);
}
fn build(dir: &Path, workload: &str, library: &str) {
    let mut source = fs::read_to_string(format!("src/bin/{workload}.rs")).unwrap();
    replace(
        &mut source,
        "use oracle_rust::sql::run_sql_with;\nuse oracle_rust::store::Store;",
        "include!(\"adapter.rs\");",
    );
    if workload == "tpch" {
        let anchor = "let (output, _elapsed_millis) = run_query_once(&mut store, query.sql);";
        replace(
            &mut source,
            anchor,
            &format!(
                "{anchor}\n{}",
                r#"fs::write(format!("{}.out",query.query_name), &output).unwrap();"#
            ),
        );
    } else {
        replace(
            &mut source,
            "// Run the five transaction types sequentially.",
            "add_secondary_indexes(&mut store); // Run the five transaction types sequentially.",
        );
        let anchor = "let total_attempts: usize = statistics_list.iter()";
        let dump = r#"for (name,_) in &verified_counts {
            let result=run_sql_with(&format!("SELECT * FROM {name}"),&mut store);
            fs::write(format!("{name}.out"),result).unwrap();
        }"#;
        replace(&mut source, anchor, &format!("{dump}\n{anchor}"));
    }
    let path = dir.join(format!("{workload}.rs"));
    fs::write(&path, source).unwrap();
    assert!(Command::new("timeout")
        .args(["90", "rustc", "--edition=2021", "-O", "-Adead_code"])
        .arg(path)
        .args(["-L", "dependency=target/release/deps", "--extern"])
        .arg(format!("oracle_rust={library}"))
        .args(["-l", "dylib:+verbatim=libsqlite3.so.0", "-o"])
        .arg(dir.join(workload))
        .status()
        .unwrap()
        .success());
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        3,
        "expected a CPU number and the path to the release rlib"
    );
    let cpu = args[1].parse::<usize>().unwrap().to_string();
    let dir = std::env::current_dir()
        .unwrap()
        .join(format!("work/resident/control-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    println!("Evidence {}", dir.display());
    fs::copy("tests/benchmark/adapter.rs", dir.join("adapter.rs")).unwrap();
    for workload in ["tpcc", "tpch"] {
        build(&dir, workload, &args[2]);
    }
    let mut engines = ["oracle", "sqlite", "indexed"];
    for round in 1..=5 {
        for engine in engines {
            let location = dir.join(engine);
            for workload in ["tpcc", "tpch"] {
                if workload == "tpch" && engine == "indexed" {
                    continue;
                }
                fs::create_dir_all(location.join("work").join(workload)).unwrap();
                let output = Command::new("timeout")
                    .args(["45", "taskset", "-c", &cpu])
                    .arg(dir.join(workload))
                    .arg(engine)
                    .current_dir(&location)
                    .output()
                    .unwrap();
                assert!(
                    output.status.success(),
                    "{}",
                    String::from_utf8_lossy(&output.stderr)
                );
                let log = String::from_utf8(output.stdout).unwrap();
                fs::write(location.join(format!("{workload}.{round}.log")), &log).unwrap();
                assert!(log.contains("completed without engine errors"), "{log}");
                let result = log
                    .lines()
                    .find(|s| s.starts_with("Overall:") || s.starts_with("Total (sum"))
                    .unwrap();
                println!("{engine} {round} {result}");
            }
        }
        verify(&dir, "sqlite");
        verify(&dir, "indexed");
        println!("Round {round} verified");
        engines.reverse();
    }
}
