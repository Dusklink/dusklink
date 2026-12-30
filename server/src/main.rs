mod backup;

use std::{env, io, net::TcpListener, path::PathBuf};

fn main() -> io::Result<()> {
    let mut addr = None;
    let mut web = None;
    let mut origin = None;
    let mut relay = None;
    let mut db = None;
    let mut backup = None;
    let mut registration = true;
    let (mut cert, mut key) = (None, None);
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!(
                    "dusklink-server [IP:PORT] [--web IP:PORT [--web-origin https://HOST] [--web-relay HOST:PORT]] [--db FILE] [--no-register] [--tls-cert chain.pem --tls-key key.pem]  (default 127.0.0.1:47830, dusklink.sqlite3)\ndusklink-server --db FILE --backup-to NEW_FILE\ndusklink-server --version"
                );
                return Ok(());
            }
            "--version" | "-V" => {
                println!("dusklink-server {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--backup-to" if backup.is_none() => {
                backup = Some(PathBuf::from(
                    args.next().ok_or(io::ErrorKind::InvalidInput)?,
                ));
            }
            "--no-register" => registration = false,
            "--web" => web = Some(args.next().ok_or(io::ErrorKind::InvalidInput)?),
            "--web-origin" => origin = Some(args.next().ok_or(io::ErrorKind::InvalidInput)?),
            "--web-relay" => relay = Some(args.next().ok_or(io::ErrorKind::InvalidInput)?),
            "--web-ice" => {
                args.next().ok_or(io::ErrorKind::InvalidInput)?;
                eprintln!(
                    "--web-ice is ignored. Calls now use the built-in relay. Use --web-relay HOST:PORT to specify its public address."
                );
            }
            "--tls-cert" | "--tls-key" => {
                let value = PathBuf::from(args.next().ok_or(io::ErrorKind::InvalidInput)?);
                if arg == "--tls-cert" {
                    cert = Some(value);
                } else {
                    key = Some(value);
                }
            }
            "--db" => {
                db = Some(PathBuf::from(args.next().ok_or(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "--db requires a database path",
                ))?))
            }
            _ if !arg.starts_with('-') && addr.is_none() => addr = Some(arg),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("Unknown option: {arg}"),
                ));
            }
        }
    }
    if let Some(destination) = backup {
        if addr.is_some()
            || web.is_some()
            || origin.is_some()
            || relay.is_some()
            || cert.is_some()
            || key.is_some()
            || !registration
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Use --backup-to only with --db",
            ));
        }
        let source = db.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "--backup-to requires --db FILE",
            )
        })?;
        backup::create(&source, &destination)?;
        println!("Verified backup written to {}", destination.display());
        return Ok(());
    }
    let listener = TcpListener::bind(addr.as_deref().unwrap_or("127.0.0.1:47830"))?;
    let db = db.unwrap_or_else(|| PathBuf::from("dusklink.sqlite3"));
    let mut server = dusklink_server::Server::open_with_registration(&db, registration)?;
    let mode = match (cert, key) {
        (Some(cert), Some(key)) => {
            server = server.with_tls(&cert, &key)?;
            "TLS, WebRTC relay"
        }
        (None, None) => "Plain TCP, trusted networks only",
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "--tls-cert and --tls-key must be used together",
            ));
        }
    };
    println!(
        "Dusklink Server listening on {}. Database {}. {mode}. Registration enabled: {registration}. Ctrl+C to stop.",
        listener.local_addr()?,
        db.display()
    );
    if let Some(bind) = web {
        server.start_web_with_relay(TcpListener::bind(bind)?, origin, relay)?;
    } else if origin.is_some() || relay.is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "--web-origin and --web-relay require --web",
        ));
    }
    server.run(listener)
}
