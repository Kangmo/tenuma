// net.rs — TCP listener + TNS session handling for the server.
use crate::store::Store;
use crate::ttc::{
    encode_tns_packet, read_tns_packet, TnsPacket, TNS_TYPE_CONNECT, TNS_TYPE_RESPONSE,
};
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

pub struct Server {
    pub port: u16,
    pub store_root: Option<String>,
    pub sid: AtomicU32,
    pub store: std::sync::Arc<Mutex<Store>>,
}

impl Server {
    pub fn new(port: u16, store_root: impl Into<String>) -> Self {
        Self::try_new(port, store_root).expect("unable to load standalone database")
    }

    pub fn try_new(port: u16, store_root: impl Into<String>) -> std::io::Result<Self> {
        let store_root = store_root.into();
        let mut store = Store::new(&store_root);
        store.load()?;
        Self::with_store(port, Some(store_root), store)
    }

    pub fn memory(port: u16) -> Self {
        Self::with_store(port, None, Store::memory()).expect("memory store cannot fail to persist")
    }

    fn with_store(port: u16, store_root: Option<String>, mut store: Store) -> std::io::Result<Self> {
        store.seed_users()?;
        Ok(Self {
            port,
            store_root,
            sid: AtomicU32::new(1),
            store: std::sync::Arc::new(Mutex::new(store)),
        })
    }

    fn next_sid(&self) -> u32 { self.sid.fetch_add(1, Ordering::Relaxed) }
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

fn handle_conn(mut stream: TcpStream, sid: u32, _store: std::sync::Arc<Mutex<Store>>) {
    // Oracle Net is client-first: the server sends NO unsolicited greeting.
    // The old greeting made sqlplus parse it as a TNS packet → ORA-12569.
    // (M9 RE evidence: oracle-rust-exp.md "M9 wire format — CONFIRMED".)
    match read_tns_packet(&mut stream) {
        Ok(Some(pkt)) => answer_connect(&mut stream, sid, &pkt),
        Ok(None) => eprintln!("session {sid}: closed before first packet"),
        Err(e) => eprintln!("session {sid}: first packet error: {e}"),
    }
    // M9 iteration 3: the client RETRANSMITS its CONNECT after a type-0x0B
    // response, so answer every type-1 packet (capped) — each attempt then
    // gets a fast signal instead of waiting out the sqlplus timeout.
    let mut answers = 0;
    loop {
        match read_tns_packet(&mut stream) {
            Ok(Some(pkt)) => {
                eprintln!(
                    "session {sid}: packet type=0x{:02x} flags=0x{:02x} body={}B head={} ascii={:?}",
                    pkt.packet_type,
                    pkt.flags,
                    pkt.body.len(),
                    hex_prefix(&pkt.body, 16),
                    String::from_utf8_lossy(&pkt.body).chars().take(48).collect::<String>(),
                );
                if pkt.packet_type == TNS_TYPE_CONNECT && answers < 5 {
                    answers += 1;
                    let response = encode_tns_packet(response_type(), response_flags(), &response_body(&stream));
                    let _ = stream.write_all(&response);
                    let _ = stream.flush();
                    eprintln!(
                        "session {sid}: re-answered CONNECT with type=0x{:02x} ({}/5)",
                        response_type(),
                        answers
                    );
                }
            }
            Ok(None) | Err(_) => break,
        }
    }
}

/// Response flags for the framed reply. Overridable via ORACLE_TNS_RESPONSE_FLAGS
/// (hex byte) for the M9 empirical iteration loop; defaults to 0.
fn response_flags() -> u8 {
    std::env::var("ORACLE_TNS_RESPONSE_FLAGS")
        .ok()
        .and_then(|v| u8::from_str_radix(v.trim(), 16).ok())
        .unwrap_or(0)
}

/// Response type for the framed reply. Overridable via ORACLE_TNS_RESPONSE_TYPE
/// (hex byte) for the M9 empirical iteration loop; defaults to the RE candidate.
fn response_type() -> u8 {
    std::env::var("ORACLE_TNS_RESPONSE_TYPE")
        .ok()
        .and_then(|v| u8::from_str_radix(v.trim(), 16).ok())
        .unwrap_or(TNS_TYPE_RESPONSE)
}

/// ORACLE_TNS_RESPONSE_BODY hex override for the M9 iteration loop;
/// None when unset, invalid, or odd-length.
fn response_body_override() -> Option<Vec<u8>> {
    let hex = std::env::var("ORACLE_TNS_RESPONSE_BODY").ok()?.trim().to_string();
    if hex.len() % 2 != 0 {
        return None;
    }
    let mut body = Vec::with_capacity(hex.len() / 2);
    let mut i = 0;
    while i < hex.len() {
        match u8::from_str_radix(&hex[i..i + 2], 16) {
            Ok(byte) => body.push(byte),
            Err(_) => return None,
        }
        i += 2;
    }
    Some(body)
}

/// RE-derived ACCEPT body (server nsgetaddr, format string at 0x1c0035c0):
/// the peer address descriptor `(REMOTE_IP=%s)(REMOTE_PORT=%s)(REMOTE_VCN=0x%lx)`
/// with VCN hardcoded 0, built from the accepted socket's peer address.
/// ORACLE_TNS_ADDRESS_PAIR prepends an ntacaddr2bnd-style ADDRESS pair
/// (M9 body-shape probe).
fn remote_descriptor(stream: &TcpStream) -> Vec<u8> {
    // ORACLE_TNS_REMOTE_IP / ORACLE_TNS_REMOTE_PORT override the peer address
    // for the M9 endpoint-semantics probe (server endpoint vs client peer).
    let ip = std::env::var("ORACLE_TNS_REMOTE_IP")
        .ok()
        .or_else(|| stream.peer_addr().ok().map(|a| a.ip().to_string()))
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let port = std::env::var("ORACLE_TNS_REMOTE_PORT")
        .ok()
        .or_else(|| stream.peer_addr().ok().map(|a| a.port().to_string()))
        .unwrap_or_else(|| "0".to_string());
    let pair = std::env::var("ORACLE_TNS_ADDRESS_PAIR").unwrap_or_default();
    format!("{pair}(REMOTE_IP={ip})(REMOTE_PORT={port})(REMOTE_VCN=0x0)").into_bytes()
}

/// Response body: hex override, else the nsgetaddr peer descriptor.
fn response_body(stream: &TcpStream) -> Vec<u8> {
    response_body_override().unwrap_or_else(|| remote_descriptor(stream))
}

/// Log the first packet and answer a CONNECT with the framed response packet.
fn answer_connect(stream: &mut TcpStream, sid: u32, pkt: &TnsPacket) {
    eprintln!(
        "session {sid}: first packet type=0x{:02x} flags=0x{:02x} cks=0x{:04x} \
         body={}B service={} head={}",
        pkt.packet_type,
        pkt.flags,
        pkt.checksum,
        pkt.body.len(),
        extract_service_name(&pkt.body).unwrap_or_else(|| "?".to_string()),
        hex_prefix(&pkt.body, 8),
    );
    if pkt.packet_type != TNS_TYPE_CONNECT {
        eprintln!("session {sid}: first packet is not CONNECT — closing");
        return;
    }
    let rtype = response_type();
    let response = encode_tns_packet(rtype, response_flags(), &response_body(stream));
    let _ = stream.write_all(&response);
    let _ = stream.flush();
    eprintln!(
        "session {sid}: sent framed response type=0x{:02x} ({}B)",
        rtype,
        response.len()
    );
}

/// Best-effort SERVICE_NAME extraction from a CONNECT body (logging only).
fn extract_service_name(body: &[u8]) -> Option<String> {
    const KEY: &str = "SERVICE_NAME=";
    let text = String::from_utf8_lossy(body);
    let start = text.find(KEY)? + KEY.len();
    let name: String = text[start..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '#' | '$'))
        .collect();
    (!name.is_empty()).then_some(name)
}

/// First `n` bytes as a compact hex string (wire-iteration logging aid).
fn hex_prefix(bytes: &[u8], n: usize) -> String {
    bytes.iter().take(n).map(|b| format!("{b:02x}")).collect()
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn resident_server_answers_client_first_connect() {
        let server = Server::memory(0);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let timeout = Duration::from_secs(3);
        let mut client = TcpStream::connect_timeout(&listener.local_addr().unwrap(), timeout).unwrap();
        let (stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(timeout)).unwrap();
        client.set_read_timeout(Some(timeout)).unwrap();
        let worker = std::thread::spawn(move || handle_conn(stream, server.next_sid(), server.store));
        client.write_all(&encode_tns_packet(TNS_TYPE_CONNECT, 0, b"(SERVICE_NAME=FREE)")).unwrap();
        let response = read_tns_packet(&mut client).unwrap().unwrap();
        drop(client);
        worker.join().unwrap();
        assert_eq!(response.packet_type, TNS_TYPE_RESPONSE);
    }
}
