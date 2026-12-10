use std::{collections::BTreeMap, fs, io, path::Path};

/// Load the trusted build output once at startup. Request paths only select keys
/// from this snapshot and are never interpreted as filesystem paths.
pub struct WebBundle {
    index: File,
    files: BTreeMap<String, File>,
}

pub struct File {
    pub body: Vec<u8>,
    pub content_type: &'static str,
    pub cache_control: &'static str,
}

impl WebBundle {
    pub fn load(root: &Path) -> io::Result<Self> {
        let index = root.join("index.html");
        if !fs::symlink_metadata(&index)?.is_file() {
            return Err(io::Error::other("--web-dir requires a regular index.html"));
        }
        let mut files = BTreeMap::new();
        load_assets(root, "", &mut files)?;
        for prefix in ["assets/", "docs/"] {
            let directory = root.join(prefix.trim_end_matches('/'));
            match fs::symlink_metadata(&directory) {
                Ok(metadata) if metadata.is_dir() => load_assets(&directory, prefix, &mut files)?,
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(Self {
            index: File::load(&index, "text/html; charset=utf-8", false)?,
            files,
        })
    }

    pub fn get(&self, path: &str) -> Option<&File> {
        let clean = path.strip_suffix('/').unwrap_or(path);
        let data = clean
            .strip_prefix("/data")
            .filter(|tail| tail.starts_with('/'))
            .unwrap_or(clean);
        let detail = data
            .strip_prefix("/feeds/")
            .or_else(|| data.strip_prefix("/archive/"))
            .is_some_and(|id| {
                !id.is_empty()
                    && id.len() <= 80
                    && id.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                    })
            });
        let strategy = path
            .trim_end_matches('/')
            .strip_prefix("/strategies/")
            .is_some_and(|id| {
                !id.is_empty()
                    && id.len() <= 128
                    && id
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
            });
        let container = clean.strip_prefix("/containers/").is_some_and(|tail| {
            let name = match tail.split_once('/') {
                Some((name, "logs" | "terminal")) => name,
                Some(_) => return false,
                None => tail,
            };
            name.len() <= 128
                && name
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        });
        let market = clean
            .strip_prefix("/markets/")
            .or_else(|| clean.strip_prefix("/data/markets/"))
            .is_some_and(|tail| match tail.split_once('/') {
                Some((pair, venue)) => market_segment(pair) && market_segment(venue),
                None => market_segment(tail),
            });
        let companies = clean == "/markets/companies"
            || clean.strip_prefix("/markets/companies/").is_some_and(|id| {
                !id.is_empty()
                    && id.len() <= 80
                    && id.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'
                    })
            });
        let old_lab = clean
            .strip_prefix("/studies")
            .filter(|tail| tail.starts_with('/'))
            .unwrap_or(clean);
        let lab = clean
            .strip_prefix("/strategies/lab/")
            .is_some_and(|id| matches!(id, "ledger" | "maker-competition") || lab_run_id(id))
            || old_lab.strip_prefix("/run/").is_some_and(lab_run_id)
            || matches!(
                old_lab,
                "/studies"
                    | "/runs"
                    | "/ledger"
                    | "/funnel"
                    | "/compare"
                    | "/series-quality"
                    | "/maker-competition"
            );
        if matches!(
            path,
            "/" | "/index.html" | "/feeds" | "/archive" | "/jobs" | "/strategies" | "/strategies/"
        ) || matches!(
            clean,
            "/system"
                | "/system/containers"
                | "/system/logs"
                | "/system/terminal"
                | "/containers"
                | "/data"
                | "/data/feeds"
                | "/data/archive"
                | "/data/jobs"
                | "/data/quality"
                | "/data/live-sources"
                | "/markets"
                | "/data/markets"
                | "/feeds"
                | "/archive"
                | "/jobs"
        ) || detail
            || strategy
            || container
            || market
            || companies
            || lab
        {
            return Some(&self.index);
        }
        let asset = match path {
            "/docs" | "/docs/" => "/docs/index.html",
            _ => path,
        };
        self.files.get(asset)
    }
}

fn market_segment(value: &str) -> bool {
    value.len() <= 128
        && value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn lab_run_id(id: &str) -> bool {
    id.parse::<i64>()
        .is_ok_and(|value| value > 0 && value.to_string() == id)
}

fn load_assets(
    directory: &Path,
    prefix: &str,
    files: &mut BTreeMap<String, File>,
) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|name| {
            !name.starts_with('.')
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        }) else {
            continue;
        };
        let kind = entry.file_type()?;
        let docs = prefix.starts_with("docs/");
        if docs && kind.is_dir() {
            load_assets(&entry.path(), &format!("{prefix}{name}/"), files)?;
        } else if kind.is_file()
            && let Some(content_type) = content_type(name, docs)
        {
            let immutable = prefix == "assets/" && hashed_asset(name);
            files.insert(
                format!("/{prefix}{name}"),
                File::load(&entry.path(), content_type, immutable)?,
            );
        }
    }
    Ok(())
}

impl File {
    pub fn write_response(&self, mut output: impl io::Write) -> io::Result<()> {
        self.write_headers(&mut output)?;
        output.write_all(&self.body)
    }

    pub fn write_headers(&self, mut output: impl io::Write) -> io::Result<()> {
        write!(
            output,
            "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\n\
         Connection: close\r\nCache-Control: {}\r\n\
         Content-Security-Policy: {DASHBOARD_CSP}\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n\r\n",
            self.content_type,
            self.body.len(),
            self.cache_control,
        )
    }

    fn load(path: &Path, content_type: &'static str, immutable: bool) -> io::Result<Self> {
        Ok(Self {
            body: fs::read(path)?,
            content_type,
            cache_control: if immutable {
                "public, max-age=31536000, immutable"
            } else {
                "no-store"
            },
        })
    }
}

fn hashed_asset(name: &str) -> bool {
    name.rsplit_once('.')
        .and_then(|(stem, _)| stem.split_at_checked(stem.len().checked_sub(8)?))
        .is_some_and(|(stem, suffix)| {
            stem.ends_with('-')
                && suffix
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        })
}

fn content_type(name: &str, docs: bool) -> Option<&'static str> {
    Some(match name.rsplit_once('.')?.1 {
        "html" if docs => "text/html; charset=utf-8",
        "json" if docs => "application/json; charset=utf-8",
        "txt" => "text/plain; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "webp" => "image/webp",
        "jpg" | "jpeg" => "image/jpeg",
        "ico" => "image/x-icon",
        _ => return None,
    })
}

pub const DASHBOARD_CSP: &str = "default-src 'none'; script-src 'self'; connect-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; font-src 'self'; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'";

pub fn valid_proxy_host(host: &str) -> bool {
    host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

pub fn read_proxy_token(path: &Path) -> io::Result<String> {
    let token =
        fs::read_to_string(path).map_err(|_| io::Error::other("cannot read proxy token file"))?;
    let token = token.strip_suffix('\n').unwrap_or(&token);
    if token.len() != 64
        || !token
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(io::Error::other(
            "proxy token must be 64 lowercase hexadecimal characters",
        ));
    }
    Ok(token.to_owned())
}

pub fn proxy_token_matches(expected: &str, supplied: &str) -> bool {
    expected.len() == supplied.len()
        && expected
            .bytes()
            .zip(supplied.bytes())
            .fold(0, |difference, (left, right)| difference | (left ^ right))
            == 0
}

pub fn parse_bind(value: &str) -> io::Result<std::net::SocketAddr> {
    let addr: std::net::SocketAddr = value
        .parse()
        .map_err(|_| io::Error::other("bind must be a numeric IP address and port"))?;
    if !allowed_ip(addr.ip()) {
        return Err(io::Error::other(
            "bind must be loopback or a chosen Tailscale IP",
        ));
    }
    Ok(addr)
}

pub fn allowed_ip(address: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    address.is_loopback()
        || match address {
            IpAddr::V4(ip) => matches!(ip.octets(), [100, 64..=127, _, _]),
            IpAddr::V6(ip) => u128::from(ip) >> 80 == 0xfd7a_115c_a1e0,
        }
}

/// Return the authority browsers send for a plain HTTP listener.
pub fn http_authority(addr: std::net::SocketAddr) -> String {
    let authority = addr.to_string();
    authority
        .strip_suffix(":80")
        .filter(|_| addr.port() == 80)
        .unwrap_or(&authority)
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dashboard_pages_load_directly() -> io::Result<()> {
        let root = std::env::temp_dir().join(format!("glitch-web-routes-{}", std::process::id()));
        fs::create_dir_all(&root)?;
        fs::write(root.join("index.html"), "<!doctype html>")?;
        fs::create_dir_all(root.join("docs/contributing"))?;
        fs::write(root.join("docs/index.html"), "<h1>Guide</h1>")?;
        fs::write(
            root.join("docs/contributing/index.html"),
            "<h1>Contributing</h1>",
        )?;
        fs::write(root.join("docs/llms.txt"), "# Guide")?;
        fs::write(root.join("docs/search.json"), "[]")?;
        let bundle = WebBundle::load(&root)?;
        fs::remove_dir_all(&root)?;
        for (path, mime) in [
            ("/docs", "text/html; charset=utf-8"),
            ("/docs/", "text/html; charset=utf-8"),
            ("/docs/contributing/index.html", "text/html; charset=utf-8"),
            ("/docs/llms.txt", "text/plain; charset=utf-8"),
            ("/docs/search.json", "application/json; charset=utf-8"),
        ] {
            let file = bundle
                .get(path)
                .ok_or_else(|| io::Error::other(format!("missing {path}")))?;
            assert_eq!(file.content_type, mime);
            assert_eq!(file.cache_control, "no-store");
        }
        for path in [
            "/system",
            "/system/containers",
            "/system/logs",
            "/system/logs/",
            "/system/terminal",
            "/data",
            "/data/feeds",
            "/data/feeds/btc-1m",
            "/data/archive",
            "/data/archive/btc-1m",
            "/data/jobs",
            "/data/quality",
            "/data/live-sources",
            "/markets",
            "/markets/news",
            "/markets/companies",
            "/markets/ETH-USDC",
            "/markets/ETH-USDC/amm.v1/",
            "/data/markets",
            "/data/markets/ETH-USDC",
            "/data/markets/ETH-USDC/amm.v1/",
            "/containers",
            "/containers/lab.worker-1",
            "/containers/lab.worker-1/logs",
            "/containers/lab.worker-1/terminal",
            "/strategies/lab/1",
            "/strategies/lab/ledger",
            "/strategies/lab/maker-competition",
        ] {
            assert!(bundle.get(path).is_some(), "{path}");
        }
        for path in [
            "/docs/missing.html",
            "/docs/../index.html",
            "/docs/%2e%2e/index.html",
            "/system/unknown",
            "/system//",
            "/api/system/containers",
            "/data/other",
            "/markets//venue",
            "/markets/ETH-USDC/%2e%2e",
            "/markets/ETH-USDC/venue/extra",
            "/data/markets//venue",
            "/data/markets/ETH-USDC/%2e%2e",
            "/data/markets/ETH-USDC/venue/extra",
            "/api/markets",
            "/data/archive/%2e%2e",
            "/containers/../logs",
            "/containers/worker/other",
            "/containers/worker/logs/extra",
            "/strategies/lab/00",
            "/strategies/lab/1/extra",
        ] {
            assert!(bundle.get(path).is_none(), "{path}");
        }
        Ok(())
    }
}
