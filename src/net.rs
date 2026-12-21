// net.rs — TCP listener + TTC session exchange for the server.
use crate::auth;
use crate::sql::ast::{Column, ColTy, Value};
use crate::sql;
use crate::store::Store;
use crate::ttc::{Packet, greeting_packet, read_packet};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

pub struct Server {
    pub port: u16,
    pub store_root: String,
    pub sid: AtomicU32,
    pub store: std::sync::Arc<Mutex<Store>>,
}

impl Server {
    pub fn new(port: u16, store_root: impl Into<String>) -> Self {
        let store_root = store_root.into();
        let store = std::sync::Arc::new(Mutex::new(Store::new(&store_root)));
        let mut s = Server { port, store_root: store_root.clone(), sid: AtomicU32::new(1), store };
        s.store.lock().unwrap().load();
        s.init_users();
        s
    }
    fn next_sid(&self) -> u32 { self.sid.fetch_add(1, Ordering::Relaxed) }
    fn init_users(&mut self) {
        let _ = self.store.lock().unwrap().mutate(|db| {
            if db.table("ORACLE_USERS").is_none() {
                db.add_table(crate::sql::ast::Table {
                    name: "ORACLE_USERS".into(),
                    cols: vec![
                        Column { name: "username".into(), ty: ColTy::Text, len: 0 },
                        Column { name: "password".into(), ty: ColTy::Text, len: 0 },
                    ],
                    rows: vec![
                        vec![Value::Text("SYS".into()), Value::Text("ORACLE".into())],
                        vec![Value::Text("SYSTEM".into()), Value::Text("SYSTEM".into())],
                    ],
                });
            }
        });
        let _ = self.store.lock().unwrap().commit();
    }
    pub fn run(&self) {
        let addr = format!("0.0.0.0:{}", self.port);
        let listener = match TcpListener::bind(&addr) {
            Ok(l) => l,
            Err(e) => { eprintln!("oracle: cannot bind {}: {}", addr, e); std::process::exit(1); }
        };
        eprintln!("oracle: listening on {}", addr);
        for stream in listener.incoming() {
            if let Ok(stream) = stream {
                let sid = self.next_sid();
                let store = self.store.clone();
                std::thread::spawn(move || handle_conn(stream, sid, store));
            }
        }
    }
}

pub fn start_server(server: &Server) {
    server.run();
}

fn handle_conn(mut stream: TcpStream, sid: u32, store: std::sync::Arc<Mutex<Store>>) {
    let _ = stream.write_all(&greeting_packet(sid));
    let _ = stream.flush();
    loop {
        let pkt = match read_packet(&mut stream) { Ok(Some(p)) => p, Ok(None) => break, Err(_) => break };
        eprintln!("session {} got packet kind={} payload={:?}", sid, pkt.kind, String::from_utf8_lossy(&pkt.payload).chars().take(60).collect::<String>());
        if pkt.kind == 0x01 {
            let uid = auth::parse_login_packet(&pkt.payload).map(|u| u.0).unwrap_or_default();
            let ok = auth::check(&uid, "ORACLE").is_ok();
            let mut ack = Packet { sid, seq: pkt.seq.wrapping_add(1), kind: 0x00, payload: b"OK".to_vec() };
            let _ = stream.write_all(&ack.encode());
            let _ = stream.flush();
            if !ok {
                continue;
            }
            continue;
        }
        if pkt.kind == 0x03 {
            let sqltext = extract_sql(&pkt.payload);
            if let Some(sql) = sqltext {
                let mut st = store.lock().unwrap();
                let out = sql::run_sql_with(&sql, &mut st);
                let mut res = Packet { sid, seq: pkt.seq.wrapping_add(1), kind: 0x03, payload: out.into_bytes() };
                let _ = stream.write_all(&res.encode());
                let _ = stream.flush();
            }
            continue;
        }
        let mut ack = Packet { sid, seq: pkt.seq.wrapping_add(1), kind: 0x00, payload: b"OK".to_vec() };
        let _ = stream.write_all(&ack.encode());
        let _ = stream.flush();
    }
}

pub fn extract_sql(payload: &[u8]) -> Option<String> {
    let t = String::from_utf8_lossy(payload);
    let up = t.to_uppercase();
    for kw in ["SELECT", "INSERT", "UPDATE", "DELETE", "CREATE", "DROP", "ALTER", "COMMIT", "ROLLBACK", "DESCRIBE", "EXPLAIN"] {
        if let Some(i) = up.find(kw) {
            let mut start = i;
            while start > 0 && up.as_bytes()[start - 1].is_ascii_alphanumeric() { start -= 1; }
            let tail = &t[start..];
            let mut end = tail.len();
            for sep in [")__", ") ]", "__", ")]", "__)"] {
                if let Some(p) = tail.rfind(sep) { end = p; break; }
            }
            let sql = tail[..end].trim().to_string();
            if !sql.is_empty() { return Some(sql); }
        }
    }
    None
}
