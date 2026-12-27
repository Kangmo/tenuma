use super::{fs, Client, Path};
use std::{collections::HashMap, ops::Range};

// The reference C driver uses these five barriers. Payment and delivery
// are assigned by district. New orders depend on the previous writer of
// each stock item and district, even when that writer is on another lane.
pub(super) const PHASES: [(&str, Range<usize>); 5] = [
    ("N", 0..200),
    ("P", 200..300),
    ("S", 300..400),
    ("D", 400..500),
    ("L", 500..600),
];

pub(super) struct Request {
    pub frame: String,
    pub reply: String,
    pub predecessors: Vec<usize>,
    pub lane: usize,
}

pub(super) struct Fixture {
    load: String,
    pub requests: Vec<Request>,
    tables: Vec<(String, String)>,
}

pub(super) fn take_record(text: &str, start: usize, end: usize) -> Option<&str> {
    text.get(start..end)?
        .strip_suffix('\n')
        .filter(|s| !s.is_empty())
}

fn schedule(requests: &str, sql: &str, replies: &str, boundaries: &str) -> Vec<Request> {
    let mut district = HashMap::new();
    let mut stock = HashMap::new();
    let mut requests = requests.lines();
    let mut offsets = boundaries.lines();
    let mut plans = Vec::new();
    let (mut text_at, mut reply_at) = (0, 0);
    for (kind, indices) in PHASES {
        for index in indices {
            let fields: Vec<_> = requests.next().unwrap().split_whitespace().collect();
            assert_eq!(kind, fields[0]);
            let key: usize = fields[1].parse().unwrap();
            let mut predecessors = Vec::new();
            if kind == "N" {
                assert_eq!(fields.len(), 14);
                predecessors.extend(district.insert(key, index));
                for item in fields[4..].iter().step_by(2) {
                    predecessors.extend(stock.insert(item.parse::<usize>().unwrap(), index));
                }
                assert!(predecessors.iter().all(|prior| *prior < index));
            }
            let (end, response_end) = offsets.next().unwrap().split_once('\t').unwrap();
            let end = end.parse().unwrap();
            let response_end = response_end.parse().unwrap();
            let body = take_record(sql, text_at, end).expect("invalid SQL boundary");
            let response =
                take_record(replies, reply_at, response_end).expect("invalid reply boundary");
            let write = body.lines().any(|line| !line.starts_with("SELECT "));
            assert_eq!(write, matches!(kind, "N" | "P" | "D"));
            let lane = if matches!(kind, "P" | "D") {
                key
            } else {
                index
            };
            plans.push(Request {
                // Client::sql adds the last newline to this byte-counted frame.
                frame: format!("@batch 1 {}\n{body}", end - text_at),
                reply: response.to_owned(),
                predecessors,
                lane,
            });
            (text_at, reply_at) = (end, response_end);
        }
    }
    assert!(requests.next().is_none() && offsets.next().is_none());
    assert_eq!((text_at, reply_at), (sql.len(), replies.len()));
    plans
}

impl Fixture {
    pub fn load(dir: &Path) -> Self {
        let read = |file: &str| fs::read_to_string(dir.join(file)).unwrap();
        let requests = schedule(
            &read("requests"),
            &read("workload.sql"),
            &read("replies.expected"),
            &read("transactions.tsv"),
        );
        let queries = read("tables.sql");
        let expected = read("tables.expected");
        let mut replies = expected.split_terminator("\n\n");
        let tables: Vec<_> = queries
            .lines()
            .map(|sql| (sql.to_owned(), format!("{}\n", replies.next().unwrap())))
            .collect();
        assert_eq!(tables.len(), 9);
        assert!(replies.next().is_none());
        Self {
            load: read("load.sql"),
            requests,
            tables,
        }
    }

    pub fn initialize(&self, client: &mut Client) {
        client.check("begin", "Begin");
        for line in self.load.lines() {
            let reply = client.sql(line);
            assert!(!reply.starts_with("ORA-"), "{reply}");
        }
        client.check("commit", "Commit");
        assert_eq!(client.sql("status"), "PRIMARY member=0 generation=2");
    }

    pub fn verify(&self, client: &mut Client, member: usize) -> Vec<String> {
        assert_eq!(
            client.sql("status"),
            format!("PRIMARY member={member} generation=402")
        );
        self.tables
            .iter()
            .map(|(sql, expected)| {
                let table = sql.strip_prefix("select * from ").unwrap();
                let actual = client.sql(sql);
                assert!(
                    same_table(table, expected, &actual),
                    "{table} differs from the serial oracle"
                );
                actual
            })
            .collect()
    }
}

pub(super) fn same_table(name: &str, expected: &str, actual: &str) -> bool {
    if expected == actual {
        return true;
    }
    if name == "WAREHOUSE" {
        // The only cross-district floating sum, W_YTD, is the last field
        // of the single warehouse. Permit sub-cent rounding noise only.
        let split = |s: &str| {
            s.trim_end()
                .rsplit_once(" | ")
                .and_then(|(prefix, value)| Some((prefix.len(), value.parse::<f64>().ok()?)))
        };
        let (Some((left, a)), Some((right, b))) = (split(expected), split(actual)) else {
            return false;
        };
        return expected[..left] == actual[..right] && (a - b).abs() < 0.000_000_1;
    }
    if !matches!(name, "ORDERS" | "ORDER_LINE" | "HISTORY") {
        return false;
    }
    let (Some((a, rows_a)), Some((b, rows_b))) =
        (expected.split_once('\n'), actual.split_once('\n'))
    else {
        return false;
    };
    let (Some((cols_a, rows_a)), Some((cols_b, rows_b))) =
        (rows_a.split_once('\n'), rows_b.split_once('\n'))
    else {
        return false;
    };
    if a != b || cols_a != cols_b {
        return false;
    }
    let mut left: Vec<_> = rows_a.lines().collect();
    let mut right: Vec<_> = rows_b.lines().collect();
    left.sort_unstable();
    right.sort_unstable();
    left == right
}
