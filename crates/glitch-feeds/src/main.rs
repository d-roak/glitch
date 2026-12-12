mod backtests;
mod binance;
mod coinbase;
mod companies;
mod coverage;
mod custom_candles;
mod evm_quotes;
mod freshness;
mod http;
mod markets;
mod mock;
mod news;
mod queue;
mod research_notes;
mod rest_endpoint;
mod sandbox_runner;
mod strategies;
mod user_feeds;

use std::{
    env, fs, io,
    net::{Ipv4Addr, SocketAddr, TcpListener},
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use coinbase::Coinbase;
use coverage::{FetcherName, Period, Registry};
use glitch_collect::{
    Error as CollectError, RequestBudget,
    binance::{CandleWindow, Unit},
    coinbase::{Backfill, CoinbaseClient, PageResponse},
};
use http::{Api, now_ms};
use queue::{Fetcher, Job, Noop, Queue, Work};
use rusqlite::Connection;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

const USAGE: &str = "usage: glitch-feeds recordings-import LIVE_SOURCES.toml ARCHIVE_ROOT VENUE INSTRUMENT [--hyperliquid-wire] < events.ndjson\n       glitch-feeds recordings-import-binance LIVE_SOURCES.toml ARCHIVE_ROOT INSTRUMENT < capture.ndjson\n       glitch-feeds recordings-import-coinbase LIVE_SOURCES.toml ARCHIVE_ROOT INSTRUMENT < frames.ndjson\n       glitch-feeds recordings-import-bitget LIVE_SOURCES.toml ARCHIVE_ROOT INSTRUMENT < frames.ndjson\n       glitch-feeds recordings-capture-bitget LIVE_SOURCES.toml ARCHIVE_ROOT INSTRUMENT SECONDS\n       glitch-feeds test-rest-endpoint (--public | --auth-env FILE) < feed.json\n       glitch-feeds collect-rest-window --public CANDLES < feed.json\n       glitch-feeds evm-rpc-check CONFIG.toml\n       glitch-feeds evm-pamm-sample RPC.toml LADDER.toml\n       glitch-feeds evm-amm-capture RPC.toml FIRST_BLOCK BLOCK_COUNT [--secondary]\n       glitch-feeds evm-amm-assemble BATCH.json [BATCH.json ...]\n       glitch-feeds serve REGISTRY ARCHIVE_ROOT JOBS.sqlite3 [BIND] [WORKERS] [MIN_FREE_BYTES] [--allowed-host HOST]... [--web-dir DIR] [--live-sources FILE] [--allow-wildcard --proxy-token-file FILE] [--research-registry FILE | --mock]";

struct ServeOptions {
    bind: SocketAddr,
    workers: usize,
    min_free_bytes: u64,
    allowed_hosts: Vec<String>,
    proxy_token: Option<String>,
    web_dir: Option<PathBuf>,
    mock: bool,
    research_registry: Option<PathBuf>,
    live_sources: Option<PathBuf>,
}

impl ServeOptions {
    fn parse(args: impl IntoIterator<Item = String>) -> Result<Self> {
        let mut args = args.into_iter();
        let mut positional = Vec::new();
        let mut allowed_hosts = Vec::new();
        let mut web_dir = None;
        let mut wildcard = false;
        let mut proxy_token_file = None;
        let mut mock = false;
        let mut research_registry = None;
        let mut live_sources = None;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--allowed-host" => {
                    let host = args.next().ok_or("missing --allowed-host value")?;
                    if !glitch_web::valid_proxy_host(&host) {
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
                "--proxy-token-file" if proxy_token_file.is_none() => {
                    proxy_token_file = Some(args.next().ok_or("missing --proxy-token-file value")?);
                }
                "--live-sources" if live_sources.is_none() => {
                    let path = args
                        .next()
                        .filter(|path| !path.is_empty() && !path.starts_with("--"));
                    live_sources = Some(PathBuf::from(path.ok_or("missing --live-sources file")?));
                }
                "--research-registry" if research_registry.is_none() => {
                    let path = args
                        .next()
                        .filter(|path| !path.is_empty() && !path.starts_with("--"));
                    research_registry = Some(PathBuf::from(
                        path.ok_or("missing --research-registry file")?,
                    ));
                }
                "--mock" if !mock => mock = true,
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
        let (bind, proxy_token) = if wildcard {
            if addr.ip() != Ipv4Addr::UNSPECIFIED || allowed_hosts.is_empty() {
                return Err(
                    "--allow-wildcard requires an IPv4 wildcard and an allowed host".into(),
                );
            }
            let path = proxy_token_file.ok_or("--allow-wildcard requires --proxy-token-file")?;
            (addr, Some(glitch_web::read_proxy_token(Path::new(&path))?))
        } else {
            if proxy_token_file.is_some() {
                return Err("--proxy-token-file requires --allow-wildcard".into());
            }
            (glitch_web::parse_bind(value)?, None)
        };
        let workers = positional.next().unwrap_or("2").parse()?;
        let min_free_bytes = positional.next().unwrap_or("1073741824").parse()?;
        if !(1..=16).contains(&workers)
            || positional.next().is_some()
            || (mock && (research_registry.is_some() || live_sources.is_some()))
        {
            return Err(USAGE.into());
        }
        Ok(Self {
            bind,
            workers,
            min_free_bytes,
            allowed_hosts,
            proxy_token,
            web_dir,
            mock,
            research_registry,
            live_sources,
        })
    }
}

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    use markets::recordings::{self, Sources};
    match args.next().as_deref() {
        Some("test-rest-endpoint") => {
            let mode = match (args.next().as_deref(), args.next(), args.next()) {
                (Some("--public"), None, None) => rest_endpoint::Mode::Public,
                (Some("--auth-env"), Some(path), None) => {
                    rest_endpoint::Mode::Authorized(PathBuf::from(path))
                }
                _ => return Err(USAGE.into()),
            };
            println!("{}", rest_endpoint::run(io::stdin().lock(), &mode)?);
            return Ok(());
        }
        Some("collect-rest-window") => {
            let candles = match (args.next().as_deref(), args.next(), args.next()) {
                (Some("--public"), Some(count), None) => count.parse::<usize>()?,
                _ => return Err(USAGE.into()),
            };
            println!(
                "{}",
                rest_endpoint::collect_public(io::stdin().lock(), candles)?
            );
            return Ok(());
        }
        Some("recordings-import") => {
            let config = args.next().ok_or(USAGE)?;
            let root = args.next().ok_or(USAGE)?;
            let venue = args.next().ok_or(USAGE)?;
            let instrument = args.next().ok_or(USAGE)?;
            let wire = match args.next().as_deref() {
                None => false,
                Some("--hyperliquid-wire") if venue == "hyperliquid" && args.next().is_none() => {
                    true
                }
                _ => return Err(USAGE.into()),
            };
            let sources = Sources::load(Some(Path::new(&config)))?;
            let input = std::io::stdin().lock();
            let root = Path::new(&root);
            let count = if wire {
                recordings::import_frames(root, &sources, &instrument, now_ms, input)?
            } else {
                recordings::append(root, &sources, &venue, &instrument, now_ms()?, input)?
            };
            println!("{count} records imported");
            return Ok(());
        }
        Some(command @ ("recordings-import-coinbase" | "recordings-import-binance")) => {
            let config = args.next().ok_or(USAGE)?;
            let root = args.next().ok_or(USAGE)?;
            let instrument = args.next().ok_or(USAGE)?;
            if args.next().is_some() {
                return Err(USAGE.into());
            }
            let sources = Sources::load(Some(Path::new(&config)))?;
            let import = if command == "recordings-import-binance" {
                recordings::import_binance
            } else {
                recordings::import_coinbase
            };
            let count = import(
                Path::new(&root),
                &sources,
                &instrument,
                now_ms()?,
                std::io::stdin().lock(),
            )?;
            println!("{count} records imported");
            return Ok(());
        }
        Some("recordings-import-bitget") => {
            let config = args.next().ok_or(USAGE)?;
            let root = args.next().ok_or(USAGE)?;
            let instrument = args.next().ok_or(USAGE)?;
            if args.next().is_some() {
                return Err(USAGE.into());
            }
            let sources = Sources::load(Some(Path::new(&config)))?;
            let count = recordings::bitget::import(
                Path::new(&root),
                &sources,
                &instrument,
                now_ms()?,
                std::io::stdin().lock(),
            )?;
            println!("{count} Bitget records imported");
            return Ok(());
        }
        Some("recordings-capture-bitget") => {
            let config = args.next().ok_or(USAGE)?;
            let root = args.next().ok_or(USAGE)?;
            let instrument = args.next().ok_or(USAGE)?;
            let seconds = args.next().ok_or(USAGE)?.parse()?;
            if args.next().is_some() {
                return Err(USAGE.into());
            }
            let sources = Sources::load(Some(Path::new(&config)))?;
            let health =
                recordings::stream::record(Path::new(&root), &sources, &instrument, seconds)?;
            println!("{}", serde_json::to_string(&health)?);
            if !health.completed() {
                return Err(
                    "Bitget capture ended without usable completion; see capture status".into(),
                );
            }
            return Ok(());
        }
        Some("evm-rpc-check") => {
            let path = args.next().ok_or(USAGE)?;
            if args.next().is_some() {
                return Err(USAGE.into());
            }
            println!("{}", evm_quotes::check_rpc(Path::new(&path))?);
            return Ok(());
        }
        Some("evm-amm-capture") => {
            let rpc = args.next().ok_or(USAGE)?;
            let first = args.next().ok_or(USAGE)?.parse()?;
            let count = args.next().ok_or(USAGE)?.parse()?;
            let secondary = match args.next().as_deref() {
                None => false,
                Some("--secondary") if args.next().is_none() => true,
                _ => return Err(USAGE.into()),
            };
            println!(
                "{}",
                evm_quotes::capture_amm(Path::new(&rpc), first, count, secondary)?
            );
            return Ok(());
        }
        Some("evm-amm-assemble") => {
            let capture = markets::replay::assembly::assemble(args, now_ms()?)?;
            let mut stdout = io::stdout().lock();
            io::Write::write_all(&mut stdout, &capture)?;
            io::Write::write_all(&mut stdout, b"\n")?;
            return Ok(());
        }
        Some("evm-pamm-sample") => {
            let rpc = args.next().ok_or(USAGE)?;
            let ladder = args.next().ok_or(USAGE)?;
            if args.next().is_some() {
                return Err(USAGE.into());
            }
            println!(
                "{}",
                evm_quotes::sample_rpc(Path::new(&rpc), Path::new(&ladder))?
            );
            return Ok(());
        }
        Some("serve") => {}
        _ => return Err(USAGE.into()),
    }
    let mut registry =
        Registry::parse(&fs::read_to_string(args.next().ok_or("missing registry")?)?)?;
    let root = PathBuf::from(args.next().ok_or("missing archive root")?);
    let database = args.next().ok_or("missing jobs database")?;
    let options = ServeOptions::parse(args)?;
    let live_sources = Sources::load(options.live_sources.as_deref())?;
    let bundle = options
        .web_dir
        .as_deref()
        .map(glitch_web::WebBundle::load)
        .transpose()?;
    if options.mock {
        registry
            .0
            .values_mut()
            .for_each(coverage::Feed::enable_mock);
    } else if registry.0.values().any(coverage::Feed::is_coinbase) {
        require_worker_priority()?;
    }
    fs::create_dir_all(&root)?;
    let _archive_guard = mock::prepare(&root, Path::new(&database), options.mock)?;
    let listener = TcpListener::bind(options.bind)?;
    // One serve process per jobs database. The lock sits on a sidecar file because on macOS a
    // `flock` on the database inode blocks SQLite's own `fcntl` locks ("database is locked").
    let mut guard_path = Path::new(&database).as_os_str().to_os_string();
    guard_path.push(".serve-lock");
    let guard = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(guard_path)?;
    guard.try_lock()?;
    let evidence_path = options.research_registry.unwrap_or_else(|| {
        Path::new(&database).with_file_name(if options.mock {
            "mock-research.sqlite3"
        } else {
            "registry.sqlite3"
        })
    });
    if !options.mock && mock::is_mock_path(&evidence_path) {
        return Err("real feed workers cannot open mock research evidence".into());
    }
    let queue = Queue::open(
        Connection::open(&database)?,
        Some(glitch_store::Registry::open_rw(&evidence_path)?),
    )?;
    if options.mock {
        let now = now_ms()?;
        let current = Period::containing(now / freshness::MINUTE_MS)?;
        let (month_start, _) = current.bounds();
        let jobs = queue.list()?;
        let periods = [current, Period::containing(month_start - 1)?];
        // Early in a month, seed the previous month for a full warm-up window.
        let count = if now / freshness::MINUTE_MS - month_start < 3 * coverage::DAY {
            2
        } else {
            1
        };
        for period in periods.into_iter().take(count) {
            let label = period.to_string();
            for feed in registry.0.values().filter(|feed| feed.fetcher.is_some()) {
                if jobs.iter().any(|job| {
                    job.feed == feed.id
                        && job.period == label
                        && matches!(job.state.as_str(), "queued" | "running" | "done")
                }) {
                    continue;
                }
                let buckets = feed.expected_at(period, now)?.len();
                if buckets > 0 {
                    let _job = queue.enqueue_enabled(&feed.id, period, buckets)?;
                }
            }
        }
    }
    companies::validate_configuration(options.mock)?;
    let markets = markets::MarketData::from_env(options.mock, &root, &live_sources)?;
    let news = news::LiveNews::from_env(options.mock, &root)?;
    let api = Arc::new(Api {
        registry,
        root,
        queue,
        min_free_bytes: options.min_free_bytes,
        markets,
        news,
        mock: options.mock,
        live_sources: Some(live_sources),
    });
    if !api.mock
        && let Some(sources) = &api.live_sources
    {
        recordings::stream::start(&api.root, sources)?;
    }
    for index in 0..options.workers {
        let api = Arc::clone(&api);
        let database = PathBuf::from(&database);
        drop(
            thread::Builder::new()
                .name(format!("feed-worker-{index}"))
                .spawn(move || {
                    let mut next_schedule_check = Instant::now();
                    loop {
                        if index == 0 && Instant::now() >= next_schedule_check {
                            next_schedule_check = Instant::now() + Duration::from_secs(1);
                            let result = http::now_ms().and_then(|now| {
                                api.run_scheduled(now, || {
                                    let floor = api.registry.disk_floor_bytes();
                                    Ok(disk_available(&api.root, floor)?
                                        && disk_available(&database, floor)?)
                                })
                            });
                            if let Err(error) = result {
                                eprintln!("feed scheduler error: {error}");
                            }
                        }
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
    let backtest_api = Arc::clone(&api);
    let runner = sandbox_runner::SandboxRunner(
        std::env::var_os("GLITCH_BACKTEST_PYTHON").map(PathBuf::from),
    );
    drop(
        thread::Builder::new()
            .name("backtest-worker".into())
            .spawn(move || {
                loop {
                    match backtests::work_one(&backtest_api.queue, &backtest_api.root, &runner) {
                        Ok(true) => continue,
                        Ok(false) => {}
                        Err(error) => eprintln!("backtest worker error: {error}"),
                    }
                    thread::sleep(Duration::from_millis(250));
                }
            })?,
    );
    http::serve(
        &api,
        listener,
        &options.allowed_hosts,
        options.proxy_token,
        bundle.as_ref(),
    )
}

fn require_worker_priority() -> Result<()> {
    let output = Command::new("ps")
        .args(["-o", "ni=", "-p", &std::process::id().to_string()])
        .output()?;
    if !output.status.success() || std::str::from_utf8(&output.stdout)?.trim().parse::<i8>()? < 10 {
        return Err("start real feed workers with nice -n 10".into());
    }
    Ok(())
}

fn disk_available(path: &Path, floor_bytes: u64) -> Result<bool> {
    let output = Command::new("df")
        .args(["-k", "--output=avail", "--"])
        .arg(path)
        .env("LC_ALL", "C")
        .output()?;
    if !output.status.success() {
        return Err("cannot check free disk space".into());
    }
    let report = std::str::from_utf8(&output.stdout)?;
    let available_kib = report
        .lines()
        .nth(1)
        .map(str::trim)
        .ok_or("missing available disk space")?
        .parse::<u64>()?;
    Ok(available_kib >= floor_bytes.div_ceil(1024))
}

impl Api {
    fn run_scheduled(&self, now: i64, disk_ok: impl Fn() -> Result<bool>) -> Result<()> {
        let managed = if self.mock {
            self.queue.user_feeds()?
        } else {
            Vec::new()
        };
        for feed in self.registry.0.values().chain(
            managed
                .iter()
                .filter(|user| user.enabled)
                .map(|user| &user.feed),
        ) {
            let Some(schedule) = feed.keep_fresh else {
                continue;
            };
            let (close, due) = schedule.latest_due(now);
            let Some(period) = feed.scheduled_bucket(close)? else {
                continue;
            };
            if !self.queue.scheduled_candidate(&feed.id, close)? {
                continue;
            }
            if !disk_ok()? {
                break;
            }
            if let Some(job) = self.queue.claim_scheduled(&feed.id, period, close, due)? {
                // Scheduled workers use noop or the explicit offline transport.
                self.run_job(
                    &job,
                    |_| Err(CollectError::InvalidCoinbaseRequest),
                    |_, _, _| Err("scheduled Binance sync is unavailable".into()),
                )?;
            }
        }
        Ok(())
    }

    fn run_next(&self) -> Result<bool> {
        if self.mock {
            return self.run_next_checked(
                |request| {
                    request.mock_response(
                        u64::try_from(now_ms().map_err(std::io::Error::other)?)
                            .map_err(std::io::Error::other)?,
                    )
                },
                |unit, directory, allow_rest| {
                    unit.collect_mock(directory, allow_rest, u64::try_from(now_ms()?)?)?;
                    Ok(unit.collected_windows(directory)?)
                },
                || Ok(()),
            );
        }
        let mut client = None;
        let mut budget = RequestBudget::new(coinbase::REQUEST_BUDGET)?;
        let mut scope = budget.scope();
        self.run_next_checked(
            |request| {
                let client = match &mut client {
                    Some(client) => client,
                    slot @ None => slot.insert(CoinbaseClient::new()?),
                };
                client.fetch_page(request, &mut scope)
            },
            binance::collector()?,
            require_worker_priority,
        )
    }

    #[cfg(test)]
    fn run_next_with(
        &self,
        fetch: impl FnMut(Backfill) -> std::result::Result<PageResponse, CollectError>,
    ) -> Result<bool> {
        self.run_next_checked(fetch, binance::collector()?, || Ok(()))
    }

    fn run_next_checked(
        &self,
        fetch: impl FnMut(Backfill) -> std::result::Result<PageResponse, CollectError>,
        collect: impl FnMut(&Unit, &Path, bool) -> Result<Vec<CandleWindow>>,
        priority: impl FnOnce() -> Result<()>,
    ) -> Result<bool> {
        let Some(job) = self.queue.claim()? else {
            return Ok(false);
        };
        if job.feed.starts_with(user_feeds::PREFIX)
            && let Err(error) = priority()
        {
            self.queue.finish(job.id, Some(&error.to_string()), false)?;
        } else {
            self.run_job(&job, fetch, collect)?;
        }
        Ok(true)
    }

    fn run_job(
        &self,
        job: &Job,
        fetch: impl FnMut(Backfill) -> std::result::Result<PageResponse, CollectError>,
        collect: impl FnMut(&Unit, &Path, bool) -> Result<Vec<CandleWindow>>,
    ) -> Result<()> {
        let period = Period::selection(&job.period)?;
        let now = now_ms()?;
        let user = if job.feed.starts_with(user_feeds::PREFIX) {
            self.queue
                .user_feeds()?
                .into_iter()
                .find(|user| user.enabled && user.feed.id == job.feed)
        } else {
            None
        };
        let feed = self
            .registry
            .0
            .get(&job.feed)
            .or(user.as_ref().map(|user| &user.feed))
            .filter(|feed| {
                job.scheduled_bucket_end_ms.is_some()
                    || feed.expected_at(period, now).is_ok_and(|buckets| {
                        i64::try_from(buckets.len()).is_ok_and(|total| {
                            job.buckets_total == total
                                || (self.mock
                                    && feed.fetcher.is_some_and(FetcherName::is_mock_hyperliquid)
                                    && job.buckets_total < total)
                                || (feed.uses_daily_sync()
                                    && job.buckets_total < total
                                    && job.buckets_total % (coverage::DAY / feed.interval_minutes)
                                        == 0)
                        })
                    })
            });
        if let Some((feed, fetcher)) = feed.and_then(|feed| Some((feed, feed.fetcher?))) {
            let work = Work {
                job,
                check_cancel: &|| self.queue.check_cancel(job.id),
                progress: &|done| self.queue.progress(job.id, done),
                record_window: &|window| {
                    self.queue.record_window(job, feed.interval_minutes, window)
                },
            };
            let result = match fetcher {
                FetcherName::MockHyperliquid | FetcherName::MockHyperliquidFunding if self.mock => {
                    coinbase::disk_guard(&self.root, self.min_free_bytes)
                        .and_then(|()| mock::hyperliquid(feed, &self.root, period, now, work))
                }
                FetcherName::MockHyperliquid | FetcherName::MockHyperliquidFunding => {
                    Err("mock Hyperliquid requires mock mode".into())
                }
                FetcherName::UniswapV3 | FetcherName::RestCandles if self.mock => {
                    let format = match fetcher {
                        FetcherName::UniswapV3 => custom_candles::WireFormat::Uniswap,
                        _ => custom_candles::WireFormat::Rest,
                    };
                    custom_candles::CustomCandles {
                        connector: &format,
                        feed,
                        root: &self.root,
                        period,
                        min_free_bytes: self.min_free_bytes,
                    }
                    .run(work)
                }
                FetcherName::UniswapV3 | FetcherName::RestCandles => {
                    Err("custom candle feeds require mock mode".into())
                }
                FetcherName::Noop => Noop.run(work),
                FetcherName::CoinbaseCandles => Coinbase {
                    feed,
                    root: &self.root,
                    period,
                    min_free_bytes: self.min_free_bytes,
                    fetch,
                }
                .run(work),
                FetcherName::BinanceKlines
                | FetcherName::BinanceUsdMKlines
                | FetcherName::BinanceUsdMMarkPriceKlines
                | FetcherName::BinanceUsdMFunding => binance::Binance {
                    feed,
                    root: &self.root,
                    period,
                    min_free_bytes: self.min_free_bytes,
                    collect,
                }
                .run(work),
            };
            let error = result.err();
            if user.is_some()
                && matches!(
                    error.as_deref().and_then(|error| error.downcast_ref()),
                    Some(CollectError::RateLimited)
                )
            {
                self.queue.stop_rate_limited(job)?;
            } else {
                let quarantined = error.as_deref().is_some_and(|error| {
                    use glitch_collect::hyperliquid_history::{CaptureError, HistoryError};
                    matches!(
                        error.downcast_ref(),
                        Some(CollectError::CoinbaseQuarantine(_))
                    ) || matches!(
                        error.downcast_ref(),
                        Some(glitch_collect::binance::Failure::Quarantine(_))
                    ) || matches!(
                        error.downcast_ref(),
                        Some(CaptureError::History(HistoryError::Quarantine(_)))
                    )
                });
                let message = error.map(|error| error.to_string());
                self.queue.finish(job.id, message.as_deref(), quarantined)?;
            }
        } else {
            self.queue.cancel_unavailable(job.id)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
