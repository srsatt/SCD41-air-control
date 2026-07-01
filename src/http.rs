use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

use anyhow::{Context, Result};

use crate::db::Db;

pub fn run_server(db: Db, port: u16, shutdown: Arc<AtomicBool>) -> Result<()> {
    let listener = TcpListener::bind(("0.0.0.0", port)).context("bind http server")?;
    listener
        .set_nonblocking(true)
        .context("set http listener nonblocking")?;
    eprintln!("http listening on 0.0.0.0:{port}");

    while !shutdown.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                let db = db.clone();
                thread::spawn(move || {
                    if let Err(error) = handle_connection(stream, db) {
                        eprintln!("http request failed: {error:#}");
                    }
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(error) => return Err(error).context("accept http connection"),
        }
    }
    Ok(())
}

fn handle_connection(mut stream: TcpStream, db: Db) -> Result<()> {
    let mut buffer = [0u8; 8192];
    let read = stream.read(&mut buffer).context("read http request")?;
    let request = String::from_utf8_lossy(&buffer[..read]);
    let request_line = request.lines().next().unwrap_or_default();
    write_response(request_line, db, &mut stream)
}

pub fn write_response<W: Write>(request_line: &str, db: Db, mut writer: W) -> Result<()> {
    let Some(target) = request_target(request_line) else {
        return write_text(&mut writer, 400, "bad request\n");
    };
    let (path, query) = split_target(target);

    match path {
        "/current" => write_current(&mut writer, db),
        "/history" => write_history(&mut writer, db, query),
        _ => write_text(&mut writer, 404, "not found\n"),
    }
}

fn request_target(request_line: &str) -> Option<&str> {
    let mut parts = request_line.split_whitespace();
    match (parts.next(), parts.next()) {
        (Some("GET"), Some(target)) => Some(target),
        _ => None,
    }
}

fn split_target(target: &str) -> (&str, &str) {
    target
        .split_once('?')
        .map_or((target, ""), |(path, query)| (path, query))
}

fn write_current<W: Write>(writer: &mut W, db: Db) -> Result<()> {
    match db.current()? {
        Some(measurement) => {
            write_headers(writer, 200, "application/json")?;
            serde_json::to_writer(writer, &measurement)?;
            Ok(())
        }
        None => write_text(writer, 404, "no measurements\n"),
    }
}

fn write_history<W: Write>(writer: &mut W, db: Db, query: &str) -> Result<()> {
    let params = parse_query(query);
    let from = match parse_timestamp(params.get("from"), "from") {
        Ok(value) => value,
        Err(error) => return write_text(writer, 400, &format!("{error:#}\n")),
    };
    let to = match parse_timestamp(params.get("to"), "to") {
        Ok(value) => value,
        Err(error) => return write_text(writer, 400, &format!("{error:#}\n")),
    };

    write_headers(writer, 200, "application/x-ndjson")?;
    db.write_history_ndjson(from, to, writer)
}

fn parse_query(query: &str) -> HashMap<&str, &str> {
    query
        .split('&')
        .filter_map(|part| part.split_once('='))
        .collect()
}

fn parse_timestamp(value: Option<&&str>, name: &str) -> Result<i64> {
    let Some(value) = value else {
        anyhow::bail!("missing {name} query parameter");
    };
    Ok(value
        .parse()
        .with_context(|| format!("invalid {name} query parameter"))?)
}

fn write_text<W: Write>(writer: &mut W, status: u16, body: &str) -> Result<()> {
    write_headers(writer, status, "text/plain; charset=utf-8")?;
    writer.write_all(body.as_bytes())?;
    Ok(())
}

fn write_headers<W: Write>(writer: &mut W, status: u16, content_type: &str) -> Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        _ => "Internal Server Error",
    };
    write!(
        writer,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nConnection: close\r\n\r\n"
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::db::Measurement;

    use super::*;

    #[test]
    fn current_endpoint_returns_latest_json() {
        let db = Db::memory().unwrap();
        db.insert(&Measurement {
            timestamp: 1,
            co2_ppm: 700,
            temperature_c: 21.0,
            humidity_percent: 42.0,
        })
        .unwrap();

        let mut response = Vec::new();
        write_response("GET /current HTTP/1.1", db, &mut response).unwrap();
        let response = String::from_utf8(response).unwrap();

        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.contains("\"co2_ppm\":700"));
    }

    #[test]
    fn history_endpoint_streams_ndjson() {
        let db = Db::memory().unwrap();
        db.insert(&Measurement {
            timestamp: 1,
            co2_ppm: 700,
            temperature_c: 21.0,
            humidity_percent: 42.0,
        })
        .unwrap();

        let mut response = Vec::new();
        write_response("GET /history?from=1&to=1 HTTP/1.1", db, &mut response).unwrap();
        let response = String::from_utf8(response).unwrap();

        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.contains("application/x-ndjson"));
        assert!(response.ends_with("}\n"));
    }

    #[test]
    fn history_endpoint_requires_range() {
        let db = Db::memory().unwrap();
        let mut response = Vec::new();
        write_response("GET /history?from=1 HTTP/1.1", db, &mut response).unwrap();
        let response = String::from_utf8(response).unwrap();

        assert!(response.starts_with("HTTP/1.1 400 Bad Request"));
        assert!(response.contains("missing to query parameter"));
    }
}
