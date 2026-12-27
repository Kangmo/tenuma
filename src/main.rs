// Oracle DBMS server and local, single-session SQL entry point.
use oracle_rust::{net::Server, numa, sql::run_sql_with, store::Store};
use std::io::{self, BufRead};

const USAGE: &str = "Usage: oracle [-srvr | --sql] [-l port] [--memory | -d dir] [--numa policy]
  -srvr, -server      start the TNS listener (default)
  -l, --listen port   TCP port (default 1521)
  --sql               execute one SQL statement per stdin line until EOF
  --memory            volatile database (default, lost on exit)
  -d, --datadir dir   load and persist db.json in this directory
  --numa policy       auto (default), off, interleave or node:N
  -h, --help          print usage";

fn run() -> io::Result<()> {
    let mut port = None;
    let mut directory = None;
    let mut memory = false;
    let mut local = false;
    let mut server = false;
    let mut policy = std::env::var("ORACLE_NUMA").unwrap_or_else(|_| "auto".into());
    let mut args = std::env::args().skip(1);
    while let Some(option) = args.next() {
        let mut value = || {
            args.next()
                .filter(|v| !v.is_empty() && !v.starts_with('-'))
                .ok_or_else(|| io::Error::other(format!("missing value for {option}")))
        };
        match option.as_str() {
            "-srvr" | "-server" => server = true,
            "--sql" => local = true,
            "--memory" => memory = true,
            "-d" | "--datadir" => directory = Some(value()?),
            "-l" | "--listen" => port = Some(value()?.parse::<u16>().map_err(io::Error::other)?),
            "--numa" => policy = value()?,
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            _ => return Err(io::Error::other(format!("unknown option {option}"))),
        }
    }
    if memory && directory.is_some() || local && (server || port.is_some()) {
        return Err(io::Error::other("conflicting startup options"));
    }
    eprintln!("oracle: NUMA {}", numa::configure(&policy)?);
    if directory.is_none() {
        eprintln!("oracle: volatile memory database, all changes lost on exit");
    }
    if local {
        let mut store = directory.map_or_else(Store::memory, Store::new);
        store.load();
        for line in io::stdin().lock().lines() {
            let line = line?;
            if !line.trim().is_empty() {
                println!("{}", run_sql_with(&line, &mut store));
            }
        }
    } else {
        let port = port.unwrap_or(1521);
        let listener = match directory {
            Some(path) => Server::new(port, path),
            None => Server::memory(port),
        };
        listener.run();
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("oracle: {error}");
        std::process::exit(2);
    }
}
