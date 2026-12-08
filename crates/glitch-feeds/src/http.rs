use std::{
    collections::BTreeMap,
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    time::{Duration, Instant},
};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{Period, Queue, Registry, Result, coverage::valid_id, queue::Job};

const HEADER_LIMIT: usize = 8192;
const BODY_LIMIT: usize = 1024;
const TIMEOUT: Duration = Duration::from_secs(2);

pub(crate) struct Api {
    pub registry: Registry,
    pub root: PathBuf,
    pub queue: Queue,
}

type Response = (u16, Value);

fn error(code: u16, message: &str) -> Response {
    (code, json!({"error": message}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SyncRequest {
    period: String,
}

struct Header<'a> {
    method: &'a str,
    target: &'a str,
    fields: BTreeMap<String, &'a str>,
    length: usize,
}

impl<'a> Header<'a> {
    fn parse(raw: &'a str) -> Option<Self> {
        let mut lines = raw.split("\r\n");
        let mut request = lines.next()?.split(' ');
        let (Some(method), Some(target), Some("HTTP/1.1"), None) = (
            request.next(),
            request.next(),
            request.next(),
            request.next(),
        ) else {
            return None;
        };
        let mut fields = BTreeMap::new();
        for line in lines {
            let (name, value) = line.split_once(':')?;
            if name.is_empty()
                || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                || !value
                    .bytes()
                    .all(|c| c == b'\t' || (b' '..=b'~').contains(&c))
                || fields
                    .insert(name.to_ascii_lowercase(), value.trim())
                    .is_some()
            {
                return None;
            }
        }
        if fields.contains_key("transfer-encoding") {
            return None;
        }
        let length = match fields.get("content-length") {
            Some(value) if !value.is_empty() && value.bytes().all(|c| c.is_ascii_digit()) => {
                value.parse().ok()?
            }
            Some(_) => return None,
            None => 0,
        };
        (length <= BODY_LIMIT).then_some(Self {
            method,
            target,
            fields,
            length,
        })
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.fields.get(name).copied()
    }
}

impl Api {
    #[cfg(test)]
    pub(crate) fn respond(&self, header: &str, body: &[u8], host: &str) -> Response {
        Header::parse(header).map_or_else(
            || error(400, "invalid request headers"),
            |header| self.route(&header, body, host),
        )
    }

    fn route(&self, header: &Header<'_>, body: &[u8], host: &str) -> Response {
        if header.header("host") != Some(host) {
            return error(403, "invalid Host");
        }
        if body.len() != header.length {
            return error(400, "invalid body length");
        }
        let (path, query) = header.target.split_once('?').unwrap_or((header.target, ""));
        let feed_path = path.strip_prefix("/api/feeds/");
        let result = match header.method {
            "POST" if query.is_empty() && !header.target.contains('?') => {
                let Some(id) = feed_path.and_then(|tail| tail.strip_suffix("/sync")) else {
                    return error(404, "unknown route");
                };
                if header.header("origin") != Some(format!("http://{host}").as_str()) {
                    return error(403, "invalid Origin");
                }
                if header.header("content-type") != Some("application/json") {
                    return error(415, "expected application/json");
                }
                let Ok(period) = serde_json::from_slice::<SyncRequest>(body)
                    .map_err(|_| ())
                    .and_then(|request| Period::parse(&request.period).map_err(|_| ()))
                else {
                    return error(400, "expected a period in YYYY-MM");
                };
                let Some(feed) = self.registry.0.get(id) else {
                    return error(404, "unknown feed");
                };
                if feed.fetcher.is_none() {
                    return error(409, "feed has no fetcher");
                }
                feed.expected(period)
                    .and_then(|buckets| self.queue.enqueue(id, period, buckets.len()))
                    .map(|job_id| (202, json!({"job_id": job_id})))
            }
            "GET" if body.is_empty() => {
                if header.target == "/api/jobs" {
                    return internal(self.queue.list().map(|jobs| (200, json!({"jobs": jobs}))));
                }
                if path != "/api/feeds" && feed_path.is_none() {
                    return error(404, "unknown route");
                }
                let Some((period, venue)) = query_parameters(query, feed_path.is_none()) else {
                    return error(
                        400,
                        "expected period=YYYY-MM and optional venue on the feeds list",
                    );
                };
                self.feeds(feed_path, period, venue)
            }
            "GET" => return error(400, "unexpected body"),
            _ => return error(405, "method not allowed"),
        };
        internal(result)
    }

    fn feeds(&self, id: Option<&str>, period: Period, venue: Option<&str>) -> Result<Response> {
        if id.is_some_and(|id| !self.registry.0.contains_key(id)) {
            return Ok(error(404, "unknown feed"));
        }
        let jobs = self.queue.list()?;
        if let Some(id) = id {
            return self.feed(id, period, &jobs, true).map(|feed| (200, feed));
        }
        let feeds = self
            .registry
            .0
            .values()
            .filter(|feed| venue.is_none_or(|venue| feed.venue == venue))
            .map(|feed| self.feed(&feed.id, period, &jobs, false))
            .collect::<Result<Vec<_>>>()?;
        Ok((200, json!({"feeds": feeds})))
    }

    fn feed(&self, id: &str, period: Period, history: &[Job], detail: bool) -> Result<Value> {
        let feed = self.registry.0.get(id).ok_or("unknown feed")?;
        let jobs: Vec<_> = history.iter().filter(|job| job.feed == id).collect();
        let period_label = period.to_string();
        let latest = jobs
            .iter()
            .find(|job| job.period == period_label)
            .map(|job| job.state.as_str());
        // Coverage always comes from the current archive, including after a no-op job.
        let coverage = self
            .registry
            .covered(id, period, |archive| archive.read(&self.root));
        let state = match (latest, &coverage) {
            (Some("queued" | "running"), _) => "syncing",
            (Some("failed"), _) | (_, Err(_)) => "failed",
            (_, Ok(buckets)) if !buckets.expected.is_empty() && buckets.gaps.is_empty() => {
                "complete"
            }
            (_, Ok(buckets)) if !buckets.covered.is_empty() => "partial",
            (_, Ok(_)) if feed.fetcher.is_none() => "no-fetcher",
            (_, Ok(_)) => "empty",
        };
        let mut value = serde_json::Map::from_iter([
            ("feed".into(), json!(feed)),
            ("period".into(), json!(period_label)),
            ("status".into(), json!(state)),
            ("live_eligible".into(), json!(false)),
        ]);
        match coverage {
            Ok(buckets) => {
                let covered = buckets.covered.len();
                let expected = buckets.expected.len();
                let fraction = if expected == 0 {
                    Value::Null
                } else {
                    json!({"numerator": covered, "denominator": expected})
                };
                value.extend([
                    ("covered_count".into(), json!(covered)),
                    ("expected_count".into(), json!(expected)),
                    ("covered_fraction".into(), fraction),
                ]);
                if detail {
                    drop(value.insert("buckets".into(), json!(buckets)));
                }
            }
            Err(error) => {
                eprintln!("archive coverage error for {id}: {error}");
                drop(value.insert("error".into(), json!("archive coverage unavailable")));
            }
        }
        if detail {
            drop(value.insert("jobs".into(), json!(jobs)));
        }
        Ok(Value::Object(value))
    }
}

fn query_parameters(query: &str, allow_venue: bool) -> Option<(Period, Option<&str>)> {
    let (mut period, mut venue) = (None, None);
    for pair in query.split('&') {
        match pair.split_once('=')? {
            ("period", value) if period.is_none() => period = Some(Period::parse(value).ok()?),
            ("venue", value) if allow_venue && venue.is_none() && valid_id(value) => {
                venue = Some(value)
            }
            _ => return None,
        }
    }
    Some((period?, venue))
}

fn internal(result: Result<Response>) -> Response {
    result.unwrap_or_else(|failure| {
        eprintln!("feed API error: {failure}");
        error(500, "internal error")
    })
}

pub(crate) fn serve(api: &Api, listener: TcpListener) -> Result<()> {
    let host = listener.local_addr()?.to_string();
    eprintln!("Glitch Feeds listening at http://{host}/");
    for incoming in listener.incoming() {
        let mut stream = incoming?;
        if let Err(error) = handle(api, &mut stream, &host) {
            eprintln!("feed HTTP request ended: {error}");
        }
    }
    Ok(())
}

fn read(stream: &mut TcpStream, buffer: &mut [u8], deadline: Instant) -> io::Result<usize> {
    let remaining = deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "request deadline elapsed",
        ));
    }
    stream.set_read_timeout(Some(remaining))?;
    stream.read(buffer)
}

fn handle(api: &Api, stream: &mut TcpStream, host: &str) -> io::Result<()> {
    stream.set_write_timeout(Some(TIMEOUT))?;
    let deadline = Instant::now() + TIMEOUT;
    let mut buffer = [0; HEADER_LIMIT + BODY_LIMIT];
    let mut used = 0;
    let header_end = loop {
        if used >= HEADER_LIMIT {
            return reply(stream, error(431, "headers too large"));
        }
        let Some(remaining) = buffer.get_mut(used..) else {
            return Ok(());
        };
        let count = read(stream, remaining, deadline)?;
        if count == 0 {
            return Ok(());
        }
        used += count;
        if let Some(end) = buffer
            .split_at(used)
            .0
            .windows(4)
            .position(|part| part == b"\r\n\r\n")
        {
            break end;
        }
    };
    if header_end + 4 > HEADER_LIMIT {
        return reply(stream, error(431, "headers too large"));
    }
    let (header_bytes, tail) = buffer.split_at_mut(header_end);
    let Some(header) = std::str::from_utf8(header_bytes)
        .ok()
        .and_then(Header::parse)
    else {
        return reply(stream, error(400, "invalid request headers"));
    };
    let Some(body) = tail.get_mut(4..4 + header.length) else {
        return reply(stream, error(400, "invalid body length"));
    };
    let mut filled = used - header_end - 4;
    if filled > body.len() {
        return reply(stream, error(400, "unexpected bytes after request"));
    }
    while filled < body.len() {
        let Some(remaining) = body.get_mut(filled..) else {
            return Ok(());
        };
        let count = read(stream, remaining, deadline)?;
        if count == 0 {
            return reply(stream, error(400, "truncated body"));
        }
        filled += count;
    }
    reply(stream, api.route(&header, body, host))
}

fn reply(stream: &mut TcpStream, (code, body): Response) -> io::Result<()> {
    let reason = match code {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        415 => "Unsupported Media Type",
        431 => "Request Header Fields Too Large",
        _ => "Internal Server Error",
    };
    let body = body.to_string();
    write!(
        stream,
        "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\n\
        Content-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\
        X-Content-Type-Options: nosniff\r\n\r\n{body}",
        body.len()
    )
}
