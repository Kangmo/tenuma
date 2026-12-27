// SQL adapter used only by the isolated comparison drivers.
use std::ffi::{c_char, c_int, c_void, CStr, CString};
type Callback =
    unsafe extern "C" fn(*mut c_void, c_int, *mut *mut c_char, *mut *mut c_char) -> c_int;
extern "C" {
    fn sqlite3_open(filename: *const c_char, db: *mut *mut c_void) -> c_int;
    fn sqlite3_exec(
        db: *mut c_void,
        sql: *const c_char,
        cb: Callback,
        arg: *mut c_void,
        error: *mut *mut c_char,
    ) -> c_int;
    fn sqlite3_close(db: *mut c_void) -> c_int;
    fn sqlite3_errmsg(db: *mut c_void) -> *const c_char;
}
// db is null only for the oracle-rust control. A successful open transfers
// one connection to this owner and Drop closes it after synchronous queries.
struct Store {
    db: *mut c_void,
    original: oracle_rust::store::Store,
    indexed: bool,
}
impl Store {
    fn memory() -> Self {
        let mode = std::env::args().nth(1).unwrap();
        assert!(matches!(mode.as_str(), "oracle" | "sqlite" | "indexed"));
        let mut db = std::ptr::null_mut();
        if mode != "oracle" {
            assert_eq!(unsafe { sqlite3_open(c":memory:".as_ptr(), &mut db) }, 0);
        }
        Self {
            db,
            original: oracle_rust::store::Store::memory(),
            indexed: mode == "indexed",
        }
    }
}
impl Drop for Store {
    fn drop(&mut self) {
        if !self.db.is_null() {
            unsafe {
                sqlite3_close(self.db);
            }
        }
    }
}
unsafe extern "C" fn collect(
    arg: *mut c_void,
    n: c_int,
    values: *mut *mut c_char,
    columns: *mut *mut c_char,
) -> c_int {
    // SAFETY: sqlite3_exec invokes this callback synchronously, passing two
    // n-element arrays of SQLite-owned, nullable, NUL-terminated strings.
    // Copy values into the caller-owned vector before returning to SQLite.
    if n <= 0 || values.is_null() || columns.is_null() {
        return 1;
    }
    std::panic::catch_unwind(|| {
        let out = &mut *(arg as *mut Vec<String>);
        let line = |fields: *mut *mut c_char| {
            std::slice::from_raw_parts(fields, n as usize)
                .iter()
                .map(|p| {
                    if p.is_null() {
                        "NULL"
                    } else {
                        CStr::from_ptr(*p).to_str().unwrap()
                    }
                })
                .collect::<Vec<_>>()
                .join(" | ")
        };
        if out.is_empty() {
            out.push(line(columns));
        }
        out.push(line(values));
        0
    })
    .unwrap_or(1)
}
fn add_secondary_indexes(store: &mut Store) {
    if !store.indexed {
        return;
    }
    for (i, definition) in [
        "stock(s_i_id,s_w_id)",
        "customer(c_id,c_d_id,c_w_id)",
        "orders(o_c_id,o_d_id,o_w_id,o_id)",
        "orders(o_d_id,o_w_id,o_carrier_id,o_id)",
        "orders(o_id,o_d_id,o_w_id)",
        "order_line(ol_o_id,ol_d_id,ol_w_id)",
        "district(d_id,d_w_id)",
        "stock(s_w_id,s_quantity)",
    ]
    .iter()
    .enumerate()
    {
        run_sql_with(&format!("CREATE INDEX ix{i} ON {definition}"), store);
    }
}

fn run_sql_with(sql: &str, store: &mut Store) -> String {
    if store.db.is_null() {
        return oracle_rust::sql::run_sql_with(sql, &mut store.original);
    }
    let translated = CString::new(
        sql.replace("DATE '", "'")
            .replace("FETCH FIRST 1 ROWS ONLY", "LIMIT 1"),
    )
    .unwrap();
    let mut out = Vec::<String>::new();
    // SAFETY: no alias of out is accessed until SQLite has returned.
    unsafe {
        let rc = sqlite3_exec(
            store.db,
            translated.as_ptr(),
            collect,
            (&mut out as *mut Vec<String>).cast(),
            std::ptr::null_mut(),
        );
        if rc != 0 {
            panic!(
                "{} {:?}",
                CStr::from_ptr(sqlite3_errmsg(store.db)).to_string_lossy(),
                &sql[..sql.len().min(250)]
            );
        }
    }
    format!(
        "{} rows selected.\n{}\n",
        out.len().saturating_sub(1),
        out.join("\n")
    )
}
