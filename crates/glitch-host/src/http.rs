use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{Config, Slot, logs};

const HEADER_LIMIT: usize = 8 * 1024;
const FOLLOW_LIMIT: usize = 2;

struct Request<'a> {
    method: &'a str,
    path: &'a str,
    query: Option<&'a str>,
    headers: BTreeMap<String, &'a str>,
}

impl<'a> Request<'a> {
    fn parse(wire: &'a str) -> Option<Self> {
        let wire = wire.strip_suffix("\r\n\r\n")?;
        let mut lines = wire.split("\r\n");
        let mut start = lines.next()?.split(' ');
        let method = start.next()?;
        let target = start.next()?;
        if !matches!(start.next(), Some("HTTP/1.1" | "HTTP/1.0"))
            || start.next().is_some()
            || !target.starts_with('/')
            || target.contains('#')
            || target.bytes().any(|byte| !byte.is_ascii_graphic())
        {
            return None;
        }
        let (path, query) = target
            .split_once('?')
            .map_or((target, None), |(path, query)| (path, Some(query)));
        let mut headers = BTreeMap::new();
        for line in lines {
            let (field, value) = line.split_once(':')?;
            if field.is_empty()
                || !field
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                || !value
                    .bytes()
                    .all(|byte| byte == b'\t' || (b' '..=b'~').contains(&byte))
                || headers
                    .insert(field.to_ascii_lowercase(), value.trim_matches([' ', '\t']))
                    .is_some()
            {
                return None;
            }
        }
        Some(Self {
            method,
            path,
            query,
            headers,
        })
    }

    fn authenticate(&self, config: &Config) -> Result<(), &'static str> {
        let secret = self
            .headers
            .get("x-glitch-host-secret")
            .ok_or("401 Unauthorized")?;
        let digest: [u8; 32] = Sha256::digest(secret.as_bytes()).into();
        // Compare fixed-width digests, with an optimization barrier on each
        // byte pair so the compiler cannot substitute an early-exit memcmp.
        let mut difference = 0;
        for (supplied, expected) in digest.iter().zip(config.secret.iter()) {
            difference |= std::hint::black_box(*supplied ^ *expected);
        }
        if difference != 0 {
            return Err("401 Unauthorized");
        }
        if self.headers.get("host") != Some(&config.host.as_str())
            || self
                .headers
                .get("origin")
                .is_some_and(|origin| *origin != config.origin)
            || self.headers.contains_key("authorization")
        {
            return Err("403 Forbidden");
        }
        Ok(())
    }
}

fn read_headers(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut result = Vec::new();
    let mut chunk = [0; 1024];
    while result.len() < HEADER_LIMIT {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        stream.set_read_timeout(Some(remaining))?;
        let count = stream.read(&mut chunk)?;
        if count == 0 {
            break;
        }
        result.extend(chunk.iter().take(count));
        if let Some(position) = result.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
            if position + 4 <= HEADER_LIMIT && position + 4 == result.len() {
                return Ok(result);
            }
            break;
        }
    }
    Err(io::Error::from(io::ErrorKind::InvalidData))
}

fn json_response(stream: &mut TcpStream, status: &str, value: &Value) -> io::Result<()> {
    let body = value.to_string();
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body.as_bytes())
}

fn error(stream: &mut TcpStream, status: &str) -> io::Result<()> {
    json_response(stream, status, &json!({"error": status}))
}

pub fn serve(config: &Config, mut stream: TcpStream) -> io::Result<()> {
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let request = match read_headers(&mut stream) {
        Ok(request) => request,
        Err(_) => return error(&mut stream, "400 Bad Request"),
    };
    let Some(request) = std::str::from_utf8(&request).ok().and_then(Request::parse) else {
        return error(&mut stream, "400 Bad Request");
    };
    if let Err(status) = request.authenticate(config) {
        return error(&mut stream, status);
    }
    if request.method != "GET" {
        return error(&mut stream, "405 Method Not Allowed");
    }
    if request.headers.contains_key("transfer-encoding")
        || request
            .headers
            .get("content-length")
            .is_some_and(|value| *value != "0")
        || (request.path != "/api/system/logs" && request.query.is_some())
    {
        return error(&mut stream, "400 Bad Request");
    }
    match request.path {
        "/api/system/containers" => match config.docker.containers() {
            Ok(value) => json_response(&mut stream, "200 OK", &value),
            Err(_) => error(&mut stream, "502 Bad Gateway"),
        },
        "/api/system/logs" => serve_logs(config, &mut stream, request.query),
        "/api/system/terminal" => json_response(
            &mut stream,
            "200 OK",
            &json!({"configured": config.terminal.is_some(), "url": config.terminal.as_ref().map(reqwest::Url::as_str)}),
        ),
        _ => error(&mut stream, "404 Not Found"),
    }
}

fn unix_seconds() -> io::Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|time| time.as_secs())
        .map_err(io::Error::other)
}

fn serve_logs(config: &Config, stream: &mut TcpStream, raw: Option<&str>) -> io::Result<()> {
    let now = unix_seconds()?;
    let Some(query) = raw.and_then(|raw| logs::Query::parse(raw, now)) else {
        return error(stream, "400 Bad Request");
    };
    let _follow = if query.follow {
        let Some(slot) = Slot::acquire(&config.follows, FOLLOW_LIMIT) else {
            return error(stream, "429 Too Many Requests");
        };
        Some(slot)
    } else {
        None
    };
    let id = match config.docker.container_id(&query.name) {
        Ok(Some(id)) => id,
        Ok(None) => return error(stream, "404 Not Found"),
        Err(_) => return error(stream, "502 Bad Gateway"),
    };
    let until = query.until.unwrap_or(if query.follow {
        now + logs::FOLLOW_SECONDS
    } else {
        now
    });
    let upstream = match config.docker.logs(&id, &query, until) {
        Ok(upstream) => upstream,
        Err(_) => return error(stream, "502 Bad Gateway"),
    };
    if query.follow {
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nX-Accel-Buffering: no\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n")?;
        let cursor = query.since.to_string();
        let end = logs::read(upstream, &query, |line| {
            let page = json!({"lines": [line], "cursor": cursor});
            writeln!(stream, "data: {page}\n")
        });
        let (status, cursor) = match end {
            Ok(logs::End::Complete) => (
                "complete",
                until.min(unix_seconds()?).max(query.since).to_string(),
            ),
            Ok(logs::End::Limit) => ("limit", cursor),
            Err(_) => ("unavailable", cursor),
        };
        let page = json!({"lines": [], "cursor": cursor, "status": status});
        return writeln!(stream, "event: end\ndata: {page}\n");
    }
    let mut lines = Vec::new();
    match logs::read(upstream, &query, |record| {
        lines.push(record);
        Ok(())
    }) {
        Ok(end) => json_response(
            stream,
            "200 OK",
            &json!({
                "lines": lines, "truncated": end == logs::End::Limit,
                "cursor": until.to_string()
            }),
        ),
        Err(_) => error(stream, "502 Bad Gateway"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const PROXY: &str = "/run/glitch-docker/api.sock";

    #[test]
    fn startup_rejects_missing_secret_and_unsafe_addresses() {
        assert!(Config::new("127.0.0.1:8080", "https://admin.example", "", None, PROXY).is_err());
        assert!(Config::new("0.0.0.0:8080", "https://admin.example", SECRET, None, PROXY).is_err());
        assert!(
            Config::new(
                "127.0.0.1:8080",
                "https://admin.example",
                SECRET,
                Some("https://admin.example:9000"),
                PROXY
            )
            .is_err()
        );
        assert!(
            Config::new(
                "127.0.0.1:8080",
                "https://admin.example",
                SECRET,
                None,
                "/run/docker.sock"
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_missing_or_forged_credentials_and_confused_origins() -> io::Result<()> {
        let config = Config::new(
            "127.0.0.1:8080",
            "https://admin.example",
            SECRET,
            None,
            PROXY,
        )?;
        let auth = |headers: &str| {
            let wire = format!("GET /api/system/terminal HTTP/1.1\r\n{headers}\r\n");
            Request::parse(&wire)
                .ok_or("400 Bad Request")?
                .authenticate(&config)
        };
        let end = format!("X-Glitch-Host-Secret: {SECRET}\r\n");
        assert_eq!(auth("Host: admin.example\r\n"), Err("401 Unauthorized"));
        assert_eq!(
            auth("Host: admin.example\r\nX-Glitch-Host-Secret: forged\r\n"),
            Err("401 Unauthorized")
        );
        assert_eq!(auth(&format!("Host: admin.example\r\n{end}")), Ok(()));
        assert_eq!(
            auth(&format!("Host: other.example\r\n{end}")),
            Err("403 Forbidden")
        );
        assert_eq!(
            auth(&format!(
                "Host: admin.example\r\nOrigin: https://other.example\r\n{end}"
            )),
            Err("403 Forbidden")
        );
        assert_eq!(
            auth(&format!(
                "Host: admin.example\r\nOrigin: https://admin.example\r\n{end}"
            )),
            Ok(())
        );
        assert_eq!(
            auth(&format!("Host: admin.example\r\n{end}{end}")),
            Err("400 Bad Request")
        );
        Ok(())
    }

    #[test]
    fn follow_slots_release_on_drop() {
        let count = std::sync::atomic::AtomicUsize::new(0);
        let first = Slot::acquire(&count, FOLLOW_LIMIT);
        let second = Slot::acquire(&count, FOLLOW_LIMIT);
        assert!(first.is_some() && second.is_some());
        assert!(Slot::acquire(&count, FOLLOW_LIMIT).is_none());
        drop(first);
        assert!(Slot::acquire(&count, FOLLOW_LIMIT).is_some());
    }
}
