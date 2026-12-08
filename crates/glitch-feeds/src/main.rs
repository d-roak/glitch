mod coinbase;
mod coverage;
mod freshness;
mod http;
mod queue;

use std::{
    env, fs,
    net::{Ipv4Addr, SocketAddr, TcpListener},
    path::PathBuf,
    sync::Arc,
    thread,
    time::Duration,
};

use coinbase::Coinbase;
use coverage::{FetcherName, Period, Registry};
use glitch_collect::{
    Error as CollectError, RequestBudget,
    coinbase::{Backfill, CoinbaseClient, PageResponse},
};
use http::{Api, now_ms};
use queue::{Fetcher, Noop, Queue, Work};
use rusqlite::Connection;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

const USAGE: &str = "usage: glitch-feeds serve REGISTRY ARCHIVE_ROOT JOBS.sqlite3 [BIND] [WORKERS] [MIN_FREE_BYTES] [--allowed-host HOST]... [--web-dir DIR] [--allow-wildcard]";

struct ServeOptions {
    bind: SocketAddr,
    workers: usize,
    min_free_bytes: u64,
    allowed_hosts: Vec<String>,
    web_dir: Option<PathBuf>,
}

impl ServeOptions {
    fn parse(args: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut args = args.into_iter();
        let mut positional = Vec::new();
        let mut allowed_hosts = Vec::new();
        let mut web_dir = None;
        let mut wildcard = false;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--allowed-host" => {
                    let host = args.next().ok_or("missing --allowed-host value")?;
                    if !valid_proxy_host(&host) {
                        return Err(
                            "--allowed-host requires a DNS name without a scheme or port".into(),
                        );
                    }
                    allowed_hosts.push(host);
                }
                "--web-dir" if web_dir.is_none() => {
                    let dir = args
                        .next()
                        .filter(|dir| !dir.is_empty() && !dir.starts_with("--"));
                    web_dir = Some(PathBuf::from(dir.ok_or("missing --web-dir value")?));
                }
                "--allow-wildcard" if !wildcard => wildcard = true,
                _ if arg.starts_with('-') => return Err(USAGE.into()),
                _ => positional.push(arg),
            }
        }
        let mut positional = positional.iter().map(String::as_str);
        let value = positional.next().unwrap_or("127.0.0.1:8080");
        let addr: SocketAddr = value
            .parse()
            .map_err(|_| "bind must be a numeric IP address and port")?;
        let bind = if addr.ip() == Ipv4Addr::UNSPECIFIED && wildcard && !allowed_hosts.is_empty() {
            addr
        } else {
            glitch_web::parse_bind(value)?
        };
        let workers = positional.next().unwrap_or("2").parse()?;
        let min_free_bytes = positional.next().unwrap_or("1073741824").parse()?;
        if !(1..=16).contains(&workers) || positional.next().is_some() {
            return Err(USAGE.into());
        }
        Ok(Self {
            bind,
            workers,
            min_free_bytes,
            allowed_hosts,
            web_dir,
        })
    }
}

fn valid_proxy_host(host: &str) -> bool {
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

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    if args.next().as_deref() != Some("serve") {
        return Err(USAGE.into());
    }
    let registry = Registry::parse(&fs::read_to_string(args.next().ok_or("missing registry")?)?)?;
    let root = PathBuf::from(args.next().ok_or("missing archive root")?);
    let database = args.next().ok_or("missing jobs database")?;
    let options = ServeOptions::parse(args)?;
    let bundle = options
        .web_dir
        .as_deref()
        .map(glitch_web::WebBundle::load)
        .transpose()?;
    if registry.0.values().any(coverage::Feed::is_coinbase) {
        let output = std::process::Command::new("ps")
            .args(["-o", "ni=", "-p", &std::process::id().to_string()])
            .output()?;
        if !output.status.success()
            || std::str::from_utf8(&output.stdout)?.trim().parse::<i8>()? < 10
        {
            return Err("start real feed workers with nice -n 10".into());
        }
        fs::create_dir_all(&root)?;
    }
    let listener = TcpListener::bind(options.bind)?;
    let guard = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&database)?;
    guard.try_lock()?;
    let queue = Queue::new(Connection::open(database)?)?;
    let api = Arc::new(Api {
        registry,
        root,
        queue,
        min_free_bytes: options.min_free_bytes,
    });
    for index in 0..options.workers {
        let api = Arc::clone(&api);
        drop(
            thread::Builder::new()
                .name(format!("feed-worker-{index}"))
                .spawn(move || {
                    loop {
                        match api.run_next() {
                            Ok(true) => continue,
                            Ok(false) => {}
                            Err(error) => eprintln!("feed worker error: {error}"),
                        }
                        thread::sleep(Duration::from_millis(250));
                    }
                })?,
        );
    }
    http::serve(&api, listener, &options.allowed_hosts, bundle.as_ref())
}

impl Api {
    fn run_next(&self) -> Result<bool> {
        let mut client = None;
        let mut budget = RequestBudget::new(coinbase::REQUEST_BUDGET)?;
        let mut scope = budget.scope();
        self.run_next_with(|request| {
            let client = match &mut client {
                Some(client) => client,
                slot @ None => slot.insert(CoinbaseClient::new()?),
            };
            client.fetch_page(request, &mut scope)
        })
    }

    fn run_next_with(
        &self,
        fetch: impl FnMut(Backfill) -> std::result::Result<PageResponse, CollectError>,
    ) -> Result<bool> {
        let Some(job) = self.queue.claim()? else {
            return Ok(false);
        };
        let period = Period::parse(&job.period)?;
        let now = now_ms()?;
        let feed = self.registry.0.get(&job.feed).filter(|feed| {
            feed.expected_at(period, now).is_ok_and(|buckets| {
                i64::try_from(buckets.len()).is_ok_and(|total| {
                    job.buckets_total == total
                        || (feed.is_coinbase()
                            && job.buckets_total < total
                            && job.buckets_total % (coverage::DAY / feed.interval_minutes) == 0)
                })
            })
        });
        if let Some((feed, fetcher)) = feed.and_then(|feed| Some((feed, feed.fetcher?))) {
            let work = Work {
                job: &job,
                progress: &|done| self.queue.progress(job.id, done),
                record_window: &|window| {
                    self.queue
                        .record_window(&job, feed.interval_minutes, window)
                },
            };
            let result = match fetcher {
                FetcherName::Noop => Noop.run(work),
                FetcherName::CoinbaseCandles => Coinbase {
                    feed,
                    root: &self.root,
                    period,
                    min_free_bytes: self.min_free_bytes,
                    fetch,
                }
                .run(work),
            };
            let error = result.err().map(|error| error.to_string());
            self.queue.finish(job.id, error.as_deref())?;
        } else {
            self.queue.cancel_unavailable(job.id)?;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
