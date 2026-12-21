// main.rs — Oracle DBMS server entry point (from-scratch Rust clone).
use oracle_rust::net::{Server, start_server};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut port: u16 = 1521;
    let mut datadir = "work/dbms-data".to_string();
    let mut help = false;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-srvr" | "-server" => { /* start server (default) */ }
            "-l" | "--listen" => { i += 1; port = args[i].parse().unwrap_or(1521); }
            "-d" | "--datadir" => { i += 1; datadir = args[i].clone(); }
            "-h" | "--help" => { help = true; }
            _ => { eprintln!("oracle: unknown option {}", args[i]); std::process::exit(2); }
        }
        i += 1;
    }
    if help {
        println!("Usage: oracle [-srvr] [-l port] [-d datadir]");
        println!("  -srvr        start the database server (default)");
        println!("  -l port      TCP listener port (default 1521)");
        println!("  -d dir       data directory (default work/dbms-data)");
        return;
    }
    let server = Server::new(port, datadir);
    start_server(&server);
}
