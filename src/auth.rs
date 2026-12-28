// auth.rs — credential surface for the clone (mirrors observed default accounts).
use crate::sql::ast::{ColTy, Table, Value};
use crate::store::Store;

pub const DEFAULT_USERS: &[(&str, &str)] = &[
    ("SYS", "ORACLE"),
    ("SYSTEM", "SYSTEM"),
    ("SCOTT", "TIGER"),
    ("OE", "OE"),
    ("HR", "HR"),
    ("APPS", "MANAGER"),
];

/// Users from the persisted ORACLE_USERS table, falling back to defaults when absent.
pub fn users_from(store: &Store) -> Vec<(String, String)> {
    if let Some(t) = store.db.table("ORACLE_USERS") {
        let mut v = Vec::new();
        for r in &t.rows {
            let u = r.get(0).map(|x| x.to_text()).unwrap_or_default();
            let p = r.get(1).map(|x| x.to_text()).unwrap_or_default();
            if !u.is_empty() { v.push((u, p)); }
        }
        if !v.is_empty() { return v; }
    }
    DEFAULT_USERS.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

pub fn check(store: &Store, user: &str, pass: &str) -> Result<(), String> {
    let u = user.to_uppercase();
    let users = users_from(store);
    for (name, pw) in &users {
        if u == *name && *pass == *pw {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn users_seed_and_check() {
        let root = "work/test-store-auth";
        let _ = std::fs::remove_dir_all(root);
        let mut st = Store::new(root);
        st.load().unwrap();
        st.seed_users().unwrap();
        let users = users_from(&st);
        assert!(users.iter().any(|(u, pw)| u == "SYS" && pw == "ORACLE"), "users: {:?}", users);
        assert!(check(&st, "SYS", "ORACLE").is_ok(), "SYS/ORACLE should pass");
        assert!(check(&st, "SYS", "WRONG").is_err(), "wrong password must fail");
        assert!(check(&st, "NOBODY", "X").is_err(), "unknown user must fail");
        // persistence: re-load store, users survive
        drop(st);
        let mut st2 = Store::new(root);
        st2.load().unwrap();
        assert_eq!(users_from(&st2).len(), users.len(), "users not persisted");
        let _ = std::fs::remove_dir_all(root);
    }
}
