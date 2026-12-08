use std::{
    io::{self, Read, Write},
    net::{IpAddr, SocketAddr, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

use super::{HOST_MARKER, Viewer, html_text, web};

const LIMIT: usize = 8192;
const TIMEOUT: Duration = Duration::from_secs(2);

fn allowed(address: IpAddr) -> bool {
    address.is_loopback()
        || match address {
            IpAddr::V4(ip) => matches!(ip.octets(), [100, 64..=127, _, _]),
            IpAddr::V6(ip) => u128::from(ip) >> 80 == 0xfd7a_115c_a1e0,
        }
}

pub fn parse_bind(value: &str) -> io::Result<SocketAddr> {
    let addr: SocketAddr = value
        .parse()
        .map_err(|_| io::Error::other("bind must be a numeric IP address and port"))?;
    if !allowed(addr.ip()) {
        return Err(io::Error::other(
            "bind must be loopback or a chosen Tailscale IP",
        ));
    }
    Ok(addr)
}

pub(super) fn serve(
    viewer: &Viewer,
    bind: SocketAddr,
    mut keep_running: impl FnMut() -> bool,
) -> io::Result<()> {
    if !allowed(bind.ip()) {
        return Err(io::Error::other(
            "bind must be loopback or a chosen Tailscale IP",
        ));
    }
    let listener = TcpListener::bind(bind)?;
    listener.set_nonblocking(true)?;
    let local = listener.local_addr()?;
    let authority = local.to_string();
    let host = if local.port() == 80 {
        authority.strip_suffix(":80").unwrap_or(&authority)
    } else {
        &authority
    };
    eprintln!("Glitch Lab listening at http://{host}/");
    while keep_running() {
        let stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(50));
                continue;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if let Err(error) = handle(viewer, stream, host) {
            eprintln!("Glitch Lab request ended: {error}");
        }
    }
    Ok(())
}

fn handle(viewer: &Viewer, mut stream: TcpStream, host: &str) -> io::Result<()> {
    let deadline = Instant::now() + TIMEOUT;
    stream.set_write_timeout(Some(TIMEOUT))?;
    let mut buffer = [0; LIMIT];
    let mut used = 0;
    while let Some(remaining) = buffer.get_mut(used..).filter(|slice| !slice.is_empty()) {
        let timeout = deadline.saturating_duration_since(Instant::now());
        if timeout.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "request header deadline elapsed",
            ));
        }
        stream.set_read_timeout(Some(timeout))?;
        let count = stream.read(remaining)?;
        if count == 0 {
            return Ok(());
        }
        used += count;
        let (bytes, _) = buffer.split_at(used);
        if let Some(end) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
            return viewer.respond(buffer.split_at(end + 4).0, host, stream);
        }
    }
    reply(
        stream,
        "431 Request Header Fields Too Large",
        "",
        "Request headers too large",
    )
}

impl Viewer {
    pub(super) fn respond(
        &self,
        request: &[u8],
        expected_host: &str,
        output: impl Write,
    ) -> io::Result<()> {
        let Ok(text) = std::str::from_utf8(request) else {
            return reply(output, "400 Bad Request", "", "Invalid request");
        };
        let mut lines = text.split("\r\n");
        let mut parts = lines.next().unwrap_or_default().split(' ');
        let (Some(method), Some(path), Some("HTTP/1.1" | "HTTP/1.0"), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return reply(output, "400 Bad Request", "", "Invalid request line");
        };
        if method != "GET" {
            return reply(
                output,
                "405 Method Not Allowed",
                "Allow: GET\r\n",
                "Only GET is supported",
            );
        }
        let mut hosts = lines
            .take_while(|line| !line.is_empty())
            .filter_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("host").then_some(value.trim())
            });
        if hosts.next() != Some(expected_host) || hosts.next().is_some() {
            return reply(
                output,
                "403 Forbidden",
                "",
                "Use the listener address shown by glitch-lab",
            );
        }
        let legacy = path.strip_prefix("/studies/").map(|tail| {
            if tail.is_empty() {
                "/".to_owned()
            } else {
                format!("/{tail}")
            }
        });
        if let Some(legacy) = legacy {
            return match self.get(&legacy) {
                Some(body) => html_reply(output, expected_host, body),
                None => reply(output, "404 Not Found", "", "Page not found"),
            };
        }
        if let Some(web) = &self.web {
            if let Some(location) = legacy_redirect(path) {
                return reply(
                    output,
                    "308 Permanent Redirect",
                    &format!("Location: {location}\r\n"),
                    "",
                );
            }
            let path = path.split_once('?').map_or(path, |(path, _)| path);
            if path == "/api" || path.starts_with("/api/") {
                return reply_web(
                    output,
                    "404 Not Found",
                    "application/json",
                    "no-store",
                    br#"{"error":"Feed API is not mounted here"}"#,
                );
            }
            return match web.response(path) {
                Ok(web::Response::Index(data)) => reply_web(
                    output,
                    "200 OK",
                    "text/html; charset=utf-8",
                    "no-cache",
                    data,
                ),
                Ok(web::Response::Asset {
                    data,
                    content_type,
                    cache_control,
                }) => reply_web(output, "200 OK", content_type, cache_control, &data),
                Ok(web::Response::InvalidPath) => {
                    reply(output, "400 Bad Request", "", "Invalid path")
                }
                Ok(web::Response::Missing) => reply(output, "404 Not Found", "", "Page not found"),
                Err(error) => {
                    eprintln!("Glitch Lab asset read failed: {error}");
                    reply(output, "500 Internal Server Error", "", "Asset unavailable")
                }
            };
        }
        match self.get(path) {
            Some(body) => html_reply(output, expected_host, body),
            None => reply(output, "404 Not Found", "", "Page not found"),
        }
    }
}

fn legacy_redirect(path: &str) -> Option<String> {
    match path {
        "/studies" => Some("/studies/".into()),
        "/runs" | "/ledger" | "/funnel" | "/compare" | "/series-quality" | "/maker-competition" => {
            Some(format!("/studies{path}"))
        }
        _ if path.strip_prefix("/run/")?.parse::<i64>().is_ok() => Some(format!("/studies{path}")),
        _ => None,
    }
}

fn reply_web(
    mut output: impl Write,
    status: &str,
    content_type: &str,
    cache_control: &str,
    body: &[u8],
) -> io::Result<()> {
    write!(
        output,
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\
         Connection: close\r\nCache-Control: {cache_control}\r\n\
         Content-Security-Policy: default-src 'self'; connect-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n\r\n",
        body.len()
    )?;
    output.write_all(body)
}

fn html_reply(output: impl Write, host: &str, body: &str) -> io::Result<()> {
    let host = format!("<span class=\"host\">{}</span>", html_text(host));
    reply(output, "200 OK", "", &body.replacen(HOST_MARKER, &host, 1))
}

fn reply(mut output: impl Write, status: &str, headers: &str, body: &str) -> io::Result<()> {
    write!(
        output,
        "HTTP/1.1 {status}\r\n{headers}Content-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\
         Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'\r\n\
         X-Content-Type-Options: nosniff\r\n\r\n{body}",
        body.len()
    )
}
