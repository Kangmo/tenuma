// Oracle DBMS server and local, single-session SQL entry point.
use oracle_rust::{ha, net::Server, numa, sql::run_sql_with, store::Store};
use std::io::{self, BufRead};

const USAGE: &str = "Usage: oracle [-srvr | --sql] [-l port] [--memory | -d dir] [--numa policy]
  --ha DIR --member N  run HA member 0 or 1 on a shared local directory
  --connect DIR       SQL session with current HA primary
  --shared-replies    use a negotiated Linux reply mapping with --connect
  --batch-workers N   send stdin as one atomic SQL batch with --connect
  --backup DIR --to NEW   copy one committed HA snapshot to a new directory
  --restore DIR --to NEW  restore a snapshot into a new HA directory
  -srvr, -server      start the TNS listener (default)
  -l, --listen port   TCP port (default 1521)
  --sql               execute one SQL statement per stdin line until EOF
  --memory            volatile database (default, lost on exit)
  -d, --datadir dir   load and persist db.json in this directory
  --numa policy       auto (default), off, interleave or node:N
  -h, --help          print usage";

fn run() -> io::Result<()> {
    let mut copy = None;
    let mut destination = None;
    let mut cluster = None;
    let mut member = None;
    let mut connect = None;
    let mut workers = None;
    let mut shared = false;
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
            "--backup" | "--restore" if copy.is_none() => copy = Some((option.clone(), value()?)),
            "--to" if destination.is_none() => destination = Some(value()?),
            "--ha" => cluster = Some(value()?),
            "--member" => member = Some(value()?.parse::<u8>().map_err(io::Error::other)?),
            "--batch-workers" if workers.is_none() => {
                workers = Some(value()?.parse::<usize>().map_err(io::Error::other)?)
            }
            "--shared-replies" if !shared => shared = true,
            "--connect" => connect = Some(value()?),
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
    let ha_mode = cluster.is_some() || connect.is_some() || copy.is_some();
    if memory && directory.is_some()
        || (workers.is_some() || shared) && connect.is_none()
        || local && (server || port.is_some())
        || cluster.is_some() != member.is_some()
        || cluster.is_some() && connect.is_some()
        || copy.is_some() != destination.is_some()
        || copy.is_some() && (cluster.is_some() || connect.is_some())
        || ha_mode && (local || server || memory || directory.is_some() || port.is_some())
    {
        return Err(io::Error::other("conflicting startup options"));
    }
    if let Some(path) = connect {
        if shared {
            return ha::connect_shared(path.as_ref(), workers);
        }
        return match workers {
            Some(n) => ha::connect_batch(path.as_ref(), n),
            None => ha::connect(path.as_ref()),
        };
    }
    eprintln!("oracle: NUMA {}", numa::configure(&policy)?);
    if let (Some((operation, source)), Some(dest)) = (copy, destination) {
        let generation = ha::copy_snapshot(source.as_ref(), dest.as_ref())?;
        println!("{operation} complete, source generation={generation}, destination={dest}");
        return Ok(());
    }
    if let (Some(path), Some(id)) = (cluster, member) {
        return ha::serve(path.as_ref(), id);
    }
    if directory.is_none() {
        eprintln!("oracle: volatile memory database, all changes lost on exit");
    }
    if local {
        let mut store = directory.map_or_else(Store::memory, Store::new);
        store.load()?;
        for line in io::stdin().lock().lines() {
            let line = line?;
            if !line.trim().is_empty() {
                println!("{}", run_sql_with(&line, &mut store));
                store.check_persistence()?;
            }
        }
    } else {
        let port = port.unwrap_or(1521);
        let listener = match directory {
            Some(path) => Server::try_new(port, path)?,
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
