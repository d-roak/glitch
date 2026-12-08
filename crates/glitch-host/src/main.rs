#![forbid(unsafe_code)]

mod docker;
mod http;
mod log_clock;
mod logs;
mod redact;

use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use std::{env, thread};

use reqwest::Url;
use sha2::{Digest, Sha256};

const CLIENT_LIMIT: usize = 16;

struct Config {
    bind: SocketAddr,
    origin: String,
    host: String,
    secret: [u8; 32],
    terminal: Option<Url>,
    docker: docker::Docker,
    follows: AtomicUsize,
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn https_url(value: &str) -> io::Result<Url> {
    let url = Url::parse(value).map_err(|_| invalid("invalid HTTPS URL"))?;
    if url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(invalid(
            "expected HTTPS URL without credentials, query or fragment",
        ));
    }
    Ok(url)
}

fn bind_address(value: &str) -> io::Result<SocketAddr> {
    let address: SocketAddr = value
        .parse()
        .map_err(|_| invalid("invalid socket address"))?;
    let ip = address.ip();
    let private = match ip {
        IpAddr::V4(ip) => ip.is_private(),
        IpAddr::V6(ip) => ip.is_unique_local(),
    };
    if !(ip.is_loopback() || ip.is_unspecified() || private) || address.port() == 0 {
        return Err(invalid(
            "expected a private, loopback or wildcard socket address",
        ));
    }
    Ok(address)
}

impl Config {
    fn new(
        bind: &str,
        origin: &str,
        secret: &str,
        terminal: Option<&str>,
        proxy: &str,
    ) -> io::Result<Self> {
        let bind = bind_address(bind)?;
        let url = https_url(origin)?;
        let canonical_origin = url.origin().ascii_serialization();
        if origin != canonical_origin {
            return Err(invalid(
                "origin must use canonical scheme and authority only",
            ));
        }
        if secret.len() != 64 || !secret.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(invalid("proxy secret must be 64 hexadecimal characters"));
        }
        let terminal = terminal.map(https_url).transpose()?;
        if terminal.as_ref().is_some_and(|terminal| {
            terminal.host_str().map(|host| host.trim_end_matches('.'))
                == url.host_str().map(|host| host.trim_end_matches('.'))
        }) {
            return Err(invalid("terminal must use a separate hostname"));
        }
        Ok(Self {
            bind,
            host: canonical_origin.trim_start_matches("https://").to_owned(),
            origin: canonical_origin,
            secret: Sha256::digest(secret.as_bytes()).into(),
            terminal,
            docker: docker::Docker::new(proxy)?,
            follows: AtomicUsize::new(0),
        })
    }
}

struct Slot<'a>(&'a AtomicUsize);

impl<'a> Slot<'a> {
    fn acquire(counter: &'a AtomicUsize, limit: usize) -> Option<Self> {
        counter
            .try_update(Ordering::AcqRel, Ordering::Relaxed, |count| {
                (count < limit).then_some(count + 1)
            })
            .ok()?;
        Some(Self(counter))
    }
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

fn required_env(name: &'static str) -> io::Result<String> {
    env::var(name).map_err(|_| invalid(name))
}

fn healthcheck(mut address: SocketAddr) -> io::Result<()> {
    if address.ip().is_unspecified() {
        address.set_ip(if address.is_ipv4() {
            Ipv4Addr::LOCALHOST.into()
        } else {
            Ipv6Addr::LOCALHOST.into()
        });
    }
    let timeout = Duration::from_secs(1);
    let mut socket = TcpStream::connect_timeout(&address, timeout)?;
    socket.set_write_timeout(Some(timeout))?;
    socket.set_read_timeout(Some(timeout))?;
    socket.write_all(
        b"GET /api/system/terminal HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )?;
    let mut status = [0; 12];
    socket.read_exact(&mut status)?;
    if &status != b"HTTP/1.1 401" {
        return Err(io::Error::other(
            "expected unauthenticated health probe to return 401",
        ));
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let mut arguments = env::args().skip(1);
    match (arguments.next().as_deref(), arguments.next()) {
        (Some("--healthcheck"), None) => {
            return healthcheck(bind_address(&required_env("GLITCH_HOST_BIND")?)?);
        }
        (None, None) => {}
        _ => return Err(invalid("unknown command argument")),
    }

    let terminal = match env::var("GLITCH_HOST_TERMINAL") {
        Ok(value) => Some(value),
        Err(env::VarError::NotPresent) => None,
        Err(_) => return Err(invalid("invalid GLITCH_HOST_TERMINAL")),
    };
    let config = Arc::new(Config::new(
        &required_env("GLITCH_HOST_BIND")?,
        &required_env("GLITCH_HOST_ORIGIN")?,
        &required_env("GLITCH_HOST_SECRET")?,
        terminal.as_deref(),
        &required_env("GLITCH_HOST_DOCKER_PROXY")?,
    )?);
    let listener = TcpListener::bind(config.bind)?;
    let connections = Arc::new(AtomicUsize::new(0));
    loop {
        let (socket, _) = listener.accept()?;
        let connections = Arc::clone(&connections);
        let config = Arc::clone(&config);
        // Keep the reservation through thread creation and response handling.
        if connections
            .try_update(Ordering::AcqRel, Ordering::Relaxed, |count| {
                (count < CLIENT_LIMIT).then_some(count + 1)
            })
            .is_err()
        {
            continue;
        }
        let active = Arc::clone(&connections);
        if thread::Builder::new()
            .spawn(move || {
                let _slot = Slot(&active);
                if let Err(error) = http::serve(&config, socket) {
                    eprintln!("request ended with I/O error ({:?})", error.kind());
                }
            })
            .is_err()
        {
            connections.fetch_sub(1, Ordering::Release);
        }
    }
}
