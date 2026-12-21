// auth.rs — credential surface for the clone (mirrors observed default accounts).
use crate::sql::ast::Value;

pub const DEFAULT_USERS: &[(&str, &str)] = &[
    ("SYS", "ORACLE"),
    ("SYSTEM", "SYSTEM"),
    ("SCOTT", "TIGER"),
    ("OE", "OE"),
    ("HR", "HR"),
    ("APPS", "MANAGER"),
];

pub fn check(user: &str, pass: &str) -> Result<(), String> {
    let u = user.to_uppercase();
    for (name, pw) in DEFAULT_USERS {
        if u == *name && pass == *pw {
            return Ok(());
        }
    }
    Err(format!("ORA-01017: invalid username/password; logon denied"))
}

pub fn parse_login_packet(payload: &[u8]) -> Option<(String, String)> {
    // CONNECT_DATA appears (plaintext or base64-obfuscated) inside the login payload.
    let text = String::from_utf8_lossy(payload);
    let uid = extract_uid(&text)?;
    Some((uid, "".to_string()))
}

fn extract_uid(text: &str) -> Option<String> {
    // UID=<user> inside CONNECT_DATA
    let up = text.to_uppercase();
    let i = up.find("UID=")?;
    let rest = &text[i + 4..];
    let end = rest.find(')').unwrap_or(rest.len());
    let uid = rest[..end].trim().to_string();
    Some(uid)
}
