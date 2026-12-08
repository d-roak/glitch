mod coverage;
mod freshness;
mod http;
mod queue;

use std::{
    env, fs,
    net::{SocketAddr, TcpListener},
    path::PathBuf,
    sync::Arc,
    thread,
    time::Duration,
};

use coverage::{FetcherName, Period, Registry};
use http::Api;
use queue::{Fetcher, Noop, Queue, Work};
use rusqlite::Connection;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn main() -> Result<()> {
    let mut args = env::args().skip(1);
    if args.next().as_deref() != Some("serve") {
        return Err(
            "usage: glitch-feeds serve REGISTRY ARCHIVE_ROOT JOBS.sqlite3 [BIND] [WORKERS]".into(),
        );
    }
    let registry = Registry::parse(&fs::read_to_string(args.next().ok_or("missing registry")?)?)?;
    let root = PathBuf::from(args.next().ok_or("missing archive root")?);
    let database = args.next().ok_or("missing jobs database")?;
    let bind: SocketAddr = args.next().as_deref().unwrap_or("127.0.0.1:8080").parse()?;
    let workers: usize = args.next().as_deref().unwrap_or("2").parse()?;
    if !bind.ip().is_loopback() || !(1..=16).contains(&workers) || args.next().is_some() {
        return Err("use a loopback address and 1 to 16 workers".into());
    }
    let listener = TcpListener::bind(bind)?;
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
    });
    for index in 0..workers {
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
    http::serve(&api, listener)
}

impl Api {
    fn run_next(&self) -> Result<bool> {
        let Some(job) = self.queue.claim()? else {
            return Ok(false);
        };
        let period = Period::parse(&job.period)?;
        let feed = self.registry.0.get(&job.feed).filter(|feed| {
            feed.expected(period)
                .is_ok_and(|buckets| i64::try_from(buckets.len()) == Ok(job.buckets_total))
        });
        if let Some((feed, FetcherName::Noop)) = feed.and_then(|feed| Some((feed, feed.fetcher?))) {
            let error = Noop
                .run(Work {
                    job: &job,
                    progress: &|done| self.queue.progress(job.id, done),
                    record_window: &|window| {
                        self.queue
                            .record_window(&job, feed.interval_minutes, window)
                    },
                })
                .err()
                .map(|error| error.to_string());
            self.queue.finish(job.id, error.as_deref())?;
        } else {
            self.queue.cancel_unavailable(job.id)?;
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
