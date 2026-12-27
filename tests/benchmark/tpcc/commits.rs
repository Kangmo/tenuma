//! Durable version of the five-phase TPC-C-derived driver. Use the real
//! client framing and the same disposable process harness as failover tests.
use super::*;
use std::sync::{Condvar, Mutex};
use std::thread;

#[path = "commits/fixture.rs"]
mod fixture;
use fixture::{Fixture, Request, PHASES};

#[test]
fn final_state_oracle_preserves_multiplicity_and_rejects_wrong_money() {
    let a = "2 rows selected.\nID\n1\n2\n";
    let b = "2 rows selected.\nID\n2\n1\n";
    assert!(fixture::same_table("ORDERS", a, b));
    assert!(!fixture::same_table(
        "ORDERS",
        a,
        "2 rows selected.\nID\n1\n1\n"
    ));
    assert!(!fixture::same_table("CUSTOMER", a, b));
    let w = "1 rows selected.\nID | W_YTD\n1 | 12.34000000001\n";
    assert!(fixture::same_table(
        "WAREHOUSE",
        w,
        &w.replace("00001", "00000")
    ));
    assert!(!fixture::same_table(
        "WAREHOUSE",
        w,
        &w.replace("12.34", "12.35")
    ));
    assert!(!fixture::same_table(
        "WAREHOUSE",
        w,
        &w.replace("1 |", "2 |")
    ));
}

#[test]
fn request_boundaries_reject_truncated_and_ambiguous_frames() {
    assert_eq!(fixture::take_record("A\nB\n", 0, 2), Some("A"));
    assert_eq!(fixture::take_record("A\nB\n", 0, 1), None);
    assert_eq!(fixture::take_record("A\nB\n", 2, 2), None);
    assert_eq!(fixture::take_record("A\nB\n", 2, 8), None);
    assert_eq!(fixture::take_record("한\n", 1, 4), None);
}

#[test]
#[ignore = "Run tests/benchmark/tpcc/commits.sh with a verified trace"]
fn durable_warehouse() {
    let root = PathBuf::from(std::env::var_os("ORACLE_COMMIT_TRACE").expect("missing trace"));
    let fixture = Fixture::load(&root);
    for clients in [1, 2, 4] {
        exercise(&fixture, clients);
    }
}

const TIMEOUT: Duration = Duration::from_secs(30);

struct Sample {
    latency: Duration,
    conflicts: usize,
}

fn send(client: &mut Client, request: &Request) -> Sample {
    let started = Instant::now();
    let mut conflicts = 0;
    loop {
        let reply = client.sql(&request.frame);
        let latency = started.elapsed();
        assert!(latency < TIMEOUT, "request deadline exceeded");
        // Retry only a definite serialization abort. A transport failure
        // or any other error invalidates the experiment.
        if reply.starts_with("ORA-08177:") {
            conflicts += 1;
            continue;
        }
        assert_eq!(reply, request.reply);
        return Sample { latency, conflicts };
    }
}

fn run_phase(clients: &mut [Client], requests: &[Request], start: usize) -> Vec<Sample> {
    let count = clients.len();
    let complete = Mutex::new(vec![false; requests.len()]);
    let ready = Condvar::new();
    thread::scope(|scope| {
        let jobs: Vec<_> = clients
            .iter_mut()
            .enumerate()
            .map(|(lane, client)| {
                let (complete, ready) = (&complete, &ready);
                scope.spawn(move || {
                    let mut samples = Vec::new();
                    for (offset, request) in requests.iter().enumerate() {
                        if request.lane % count != lane {
                            continue;
                        }
                        if !request.predecessors.is_empty() {
                            let (done, _) = ready
                                .wait_timeout_while(complete.lock().unwrap(), TIMEOUT, |done| {
                                    request.predecessors.iter().any(|&i| !done[i - start])
                                })
                                .unwrap();
                            assert!(
                                request.predecessors.iter().all(|&i| done[i - start]),
                                "predecessor deadline exceeded"
                            );
                        }
                        samples.push(send(client, request));
                        complete.lock().unwrap()[offset] = true;
                        ready.notify_all();
                    }
                    samples
                })
            })
            .collect();
        jobs.into_iter()
            .flat_map(|job| job.join().unwrap())
            .collect()
    })
}

fn percentile(sorted: &[Duration], percent: usize) -> Duration {
    sorted[(sorted.len() * percent).div_ceil(100) - 1]
}

#[test]
fn nearest_rank_uses_tail_samples() {
    let sorted: Vec<_> = (1..=200).map(Duration::from_micros).collect();
    assert_eq!(percentile(&sorted, 50).as_micros(), 100);
    assert_eq!(percentile(&sorted, 95).as_micros(), 190);
    assert_eq!(percentile(&sorted, 99).as_micros(), 198);
    assert_eq!(percentile(&sorted[..1], 99).as_micros(), 1);
}

fn report(clients: usize, label: &str, samples: &[Sample], elapsed: Duration) {
    let mut latencies: Vec<_> = samples.iter().map(|s| s.latency).collect();
    latencies.sort_unstable();
    let conflicts: usize = samples.iter().map(|s| s.conflicts).sum();
    let micros = |p| percentile(&latencies, p).as_micros();
    println!("clients={clients} phase={label} count={} conflicts={conflicts} wall_us={} ops_s={:.2} p50_us={} p95_us={} p99_us={} max_us={}",
        samples.len(), elapsed.as_micros(), samples.len() as f64 / elapsed.as_secs_f64(),
        micros(50),micros(95),micros(99),micros(100));
}

fn standby(dir: &Cluster) -> Member {
    let log = dir.0.join("standby.log");
    let mut member = Member(
        Command::new(ORACLE)
            .arg("--ha")
            .arg(&dir.0)
            .args(["--member", "1"])
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + TIMEOUT;
    while Instant::now() < deadline {
        assert_eq!(member.0.try_wait().unwrap(), None);
        if fs::read_to_string(&log)
            .unwrap()
            .contains("standby member=1 generation=2\n")
        {
            return member;
        }
        thread::sleep(Duration::from_millis(15));
    }
    panic!("standby failed to load the fixture");
}

fn exercise(fixture: &Fixture, count: usize) {
    let dir = Cluster::new("durable-warehouse");
    let mut primary = dir.start("0");
    let mut control = dir.primary("0", &mut primary);
    fixture.initialize(&mut control);
    let mut replica = standby(&dir);
    let mut clients: Vec<_> = (0..count)
        .map(|_| {
            let client = Client::connect(&dir.0).unwrap();
            client.0.set_write_timeout(Some(TIMEOUT)).unwrap();
            client
        })
        .collect();

    let mut times = Vec::new();
    let mut phases = Vec::new();
    let started = Instant::now();
    for (phase, range) in PHASES {
        let before = Instant::now();
        let samples = run_phase(&mut clients, &fixture.requests[range.clone()], range.start);
        phases.push((phase, range.clone(), before.elapsed()));
        assert_eq!(samples.len(), range.len());
        times.extend(samples);
    }
    let elapsed = started.elapsed();
    drop(clients);

    let acknowledged = fixture.verify(&mut control, 0);
    control.check("begin", "Begin");
    control.check("update warehouse set w_ytd=0 where w_id=1", "1 row updated");
    drop(primary);
    let mut promoted = dir.primary("1", &mut replica);
    assert_eq!(fixture.verify(&mut promoted, 1), acknowledged);
    drop(replica);
    let mut restarted = dir.start("0");
    let mut cold = dir.primary("0", &mut restarted);
    assert_eq!(fixture.verify(&mut cold, 0), acknowledged);

    // Emit rates only after both independent recovery comparisons pass.
    for (phase, range, duration) in phases {
        report(count, phase, &times[range], duration);
    }
    report(count, "all", &times, elapsed);
    println!("PASS clients={count} commits=400 reads=200 generation=402 recovered_tables=9");
}
