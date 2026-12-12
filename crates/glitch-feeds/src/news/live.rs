use std::{
    collections::HashSet,
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError, RwLock,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use glitch_collect::{FeedClient, FeedReply, FeedValidators, RequestBudget, valid_feed_url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use url::Url;

use super::{Article, parse};
use crate::{Result, coverage::valid_id, http::now_ms};

const RETENTION_MS: i64 = 14 * 86_400_000;
const MAX_PER_SOURCE: usize = 200;
const MAX_CONFIG_BYTES: u64 = 32 * 1024;
// 16 entries of at most 80 + 120 + 2048 bytes plus JSON escaping stay far below this.
const MAX_CUSTOM_BYTES: u64 = 64 * 1024;
const MAX_SOURCES: usize = 16;
pub(crate) const MAX_CUSTOM: usize = 16;
const MAX_NAME_BYTES: usize = 120;
const MAX_URL_BYTES: usize = 2048;
const CUSTOM_PREFIX: &str = "custom-";
const CUSTOM_FILE: &str = "news-custom.json";
const INTERVAL: Duration = Duration::from_secs(900);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    sources: Vec<ConfiguredSource>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfiguredSource {
    id: String,
    name: String,
    url: String,
    terms: String,
    enabled: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CustomFile {
    sources: Vec<CustomSource>,
    /// IDs of configured sources hidden from the dashboard.
    #[serde(default)]
    removed: Vec<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CustomSource {
    id: String,
    name: String,
    url: String,
}

/// Configured sources carry publisher terms from the TOML file. Custom sources
/// come from the dashboard and have no terms on record.
enum Kind {
    Configured { terms: String, enabled: bool },
    Custom,
}

struct Entry {
    id: String,
    name: String,
    url: Url,
    kind: Kind,
    articles: Vec<Article>,
    last_fetch: Option<i64>,
    status: &'static str,
    error: Option<String>,
    validators: FeedValidators,
    // Only configured sources are hidden; custom sources are deleted outright.
    removed: bool,
}

impl Entry {
    fn new(id: String, name: String, url: Url, kind: Kind) -> Self {
        let status = Self::initial_status(&kind);
        Self {
            id,
            name,
            url,
            kind,
            articles: Vec::new(),
            last_fetch: None,
            status,
            error: None,
            validators: FeedValidators::default(),
            removed: false,
        }
    }

    fn initial_status(kind: &Kind) -> &'static str {
        match kind {
            Kind::Configured { enabled: false, .. } => "disabled",
            Kind::Configured { enabled: true, .. } | Kind::Custom => "pending",
        }
    }

    /// Hides the source and drops its articles and fetch state, so a restore
    /// starts as fresh as a newly loaded source.
    fn hide(&mut self) {
        self.removed = true;
        self.articles.clear();
        self.last_fetch = None;
        self.status = Self::initial_status(&self.kind);
        self.error = None;
        self.validators = FeedValidators::default();
    }

    fn polled(&self) -> bool {
        !self.removed
            && match self.kind {
                Kind::Configured { enabled, .. } => enabled,
                Kind::Custom => true,
            }
    }

    fn summary(&self) -> Value {
        let (terms, custom) = match &self.kind {
            Kind::Configured { terms, .. } => (Some(terms.as_str()), false),
            Kind::Custom => (None, true),
        };
        json!({"id": self.id, "name": self.name, "status": self.status,
            "last_fetch": self.last_fetch, "error": self.error, "terms": terms, "custom": custom})
    }
}

pub(crate) enum Added {
    Created(Value),
    DuplicateUrl,
    Full,
}

pub(crate) enum Removed {
    Deleted,
    Missing,
}

pub(crate) struct LiveNews {
    entries: Arc<RwLock<Vec<Entry>>>,
    custom_path: PathBuf,
    wake: Sender<()>,
    // Held until `start` hands it to the poller, so a wake sent before then
    // queues instead of failing.
    waiting: Mutex<Option<Receiver<()>>>,
}

/// Shared by the startup loader and `POST /api/news/sources`.
pub(crate) fn valid_custom(name: &str, url: &str) -> Option<(String, Url)> {
    let name = name.trim();
    if name.is_empty() || name.len() > MAX_NAME_BYTES || url.len() > MAX_URL_BYTES {
        return None;
    }
    let url = Url::parse(url).ok().filter(valid_feed_url)?;
    Some((name.to_owned(), url))
}

fn read_bounded(path: &Path, limit: u64, too_large: &str) -> Result<Option<String>> {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let mut contents = String::new();
    file.take(limit + 1).read_to_string(&mut contents)?;
    if contents.len() as u64 > limit {
        return Err(too_large.into());
    }
    Ok(Some(contents))
}

fn slug(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_owned()
}

/// `custom-<slug>`, or `custom-<slug>-N` on collision, always within 80 bytes.
fn custom_id(name: &str, taken: impl Fn(&str) -> bool) -> Option<String> {
    let slug = match slug(name) {
        slug if slug.is_empty() => "feed".to_owned(),
        slug => slug,
    };
    (1..=MAX_SOURCES + MAX_CUSTOM + 1).find_map(|n| {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!("-{n}")
        };
        let room = 80 - CUSTOM_PREFIX.len() - suffix.len();
        let base = slug[..slug.len().min(room)].trim_end_matches('-');
        let id = format!("{CUSTOM_PREFIX}{base}{suffix}");
        (valid_id(&id) && !taken(&id)).then_some(id)
    })
}

impl LiveNews {
    pub(crate) fn from_env(mock: bool, root: &Path) -> Result<Option<Self>> {
        if mock {
            return Ok(None);
        }
        let config = std::env::var_os("GLITCH_NEWS_CONFIG").map(PathBuf::from);
        let news = Self::load(config.as_deref(), root)?;
        news.start()?;
        Ok(Some(news))
    }

    /// Reads both source lists without starting the poller.
    pub(crate) fn load(config: Option<&Path>, root: &Path) -> Result<Self> {
        let mut entries = Vec::new();
        if let Some(path) = config {
            let contents = read_bounded(
                path,
                MAX_CONFIG_BYTES,
                "news source configuration exceeds 32 KiB",
            )?
            .ok_or_else(|| format!("missing news source configuration {}", path.display()))?;
            let config: Config = toml::from_str(&contents)?;
            if config.sources.len() > MAX_SOURCES {
                return Err("invalid or duplicate news source configuration".into());
            }
            for source in config.sources {
                let (Some((name, url)), true, true) = (
                    valid_custom(&source.name, &source.url),
                    valid_id(&source.id),
                    Url::parse(&source.terms).is_ok_and(|url| url.scheme() == "https"),
                ) else {
                    return Err("invalid or duplicate news source configuration".into());
                };
                let kind = Kind::Configured {
                    terms: source.terms,
                    enabled: source.enabled,
                };
                entries.push(Entry::new(source.id, name, url, kind));
            }
        }
        let custom_path = root.join(CUSTOM_FILE);
        if let Some(contents) = read_bounded(
            &custom_path,
            MAX_CUSTOM_BYTES,
            "news-custom.json exceeds 64 KiB",
        )? {
            let file: CustomFile = serde_json::from_str(&contents)
                .map_err(|error| format!("invalid {}: {error}", custom_path.display()))?;
            if file.sources.len() > MAX_CUSTOM {
                return Err(format!(
                    "{} lists more than {MAX_CUSTOM} feeds",
                    custom_path.display()
                )
                .into());
            }
            for source in file.sources {
                let Some((name, url)) = valid_custom(&source.name, &source.url)
                    .filter(|_| valid_id(&source.id) && source.id.starts_with(CUSTOM_PREFIX))
                else {
                    return Err(
                        format!("invalid custom news feed in {}", custom_path.display()).into(),
                    );
                };
                entries.push(Entry::new(source.id, name, url, Kind::Custom));
            }
            let mut removed = HashSet::new();
            for id in file.removed {
                if !removed.insert(id.clone()) {
                    return Err(
                        format!("{} removes {id:?} more than once", custom_path.display()).into(),
                    );
                }
                let Some(entry) = entries
                    .iter_mut()
                    .find(|entry| entry.id == id && matches!(entry.kind, Kind::Configured { .. }))
                else {
                    return Err(format!(
                        "{} removes {id:?}, which is not a configured news source",
                        custom_path.display()
                    )
                    .into());
                };
                entry.removed = true;
            }
        }
        let mut ids = HashSet::new();
        let mut urls = HashSet::new();
        if entries
            .iter()
            .any(|entry| !ids.insert(entry.id.as_str()) || !urls.insert(entry.url.as_str()))
        {
            return Err("invalid or duplicate news source configuration".into());
        }
        let (wake, waiting) = mpsc::channel();
        Ok(Self {
            entries: Arc::new(RwLock::new(entries)),
            custom_path,
            wake,
            waiting: Mutex::new(Some(waiting)),
        })
    }

    fn start(&self) -> Result<()> {
        let wake = self
            .waiting
            .lock()
            .map_err(|_| "news wake lock poisoned")?
            .take()
            .ok_or("news poller already started")?;
        let shared = Arc::clone(&self.entries);
        drop(
            thread::Builder::new()
                .name("crypto-news".into())
                .spawn(move || {
                    if let Err(error) = collect(&shared, &wake) {
                        eprintln!("news poller stopped: {error}");
                    }
                })?,
        );
        Ok(())
    }

    pub(super) fn snapshot(&self, now: i64) -> (Vec<Article>, Vec<Value>) {
        let entries = self.entries.read().unwrap_or_else(PoisonError::into_inner);
        let mut items = Vec::new();
        let mut sources = Vec::new();
        for entry in entries.iter().filter(|entry| !entry.removed) {
            items.extend(
                entry
                    .articles
                    .iter()
                    .filter(|item| recent(item, now))
                    .cloned(),
            );
            sources.push(entry.summary());
        }
        (items, sources)
    }

    pub(crate) fn add(&self, name: String, url: Url) -> Result<Added> {
        // The write lock also serialises file writes between concurrent requests.
        let mut entries = self
            .entries
            .write()
            .map_err(|_| "news cache lock poisoned")?;
        if let Some(index) = entries.iter().position(|entry| entry.url == url) {
            // Posting the URL of a hidden configured source restores it with its
            // own ID, name and terms.
            let Some(entry) = entries.get_mut(index).filter(|entry| entry.removed) else {
                return Ok(Added::DuplicateUrl);
            };
            entry.removed = false;
            let source = entry.summary();
            if let Err(error) = self.persist(&entries) {
                if let Some(entry) = entries.get_mut(index) {
                    entry.removed = true;
                }
                return Err(error);
            }
            drop(entries);
            self.wake_poller();
            return Ok(Added::Created(source));
        }
        if entries
            .iter()
            .filter(|entry| matches!(entry.kind, Kind::Custom))
            .count()
            >= MAX_CUSTOM
        {
            return Ok(Added::Full);
        }
        let id = custom_id(&name, |id| entries.iter().any(|entry| entry.id == id))
            .ok_or("no free custom news feed ID")?;
        entries.push(Entry::new(id, name, url, Kind::Custom));
        if let Err(error) = self.persist(&entries) {
            drop(entries.pop());
            return Err(error);
        }
        let source = entries.last().ok_or("missing added news feed")?.summary();
        drop(entries);
        self.wake_poller();
        Ok(Added::Created(source))
    }

    fn wake_poller(&self) {
        if self.wake.send(()).is_err() {
            eprintln!("news poller is not running; the new feed waits for a restart");
        }
    }

    pub(crate) fn remove(&self, id: &str) -> Result<Removed> {
        let mut entries = self
            .entries
            .write()
            .map_err(|_| "news cache lock poisoned")?;
        let Some((index, entry)) = entries
            .iter_mut()
            .enumerate()
            .find(|(_, entry)| entry.id == id && !entry.removed)
        else {
            return Ok(Removed::Missing);
        };
        if matches!(entry.kind, Kind::Configured { .. }) {
            // Configured sources stay in the TOML file, so hide them instead.
            entry.removed = true;
            if let Err(error) = self.persist(&entries) {
                if let Some(entry) = entries.get_mut(index) {
                    entry.removed = false;
                }
                return Err(error);
            }
            if let Some(entry) = entries.get_mut(index) {
                entry.hide();
            }
            return Ok(Removed::Deleted);
        }
        let entry = entries.remove(index);
        if let Err(error) = self.persist(&entries) {
            entries.insert(index, entry);
            return Err(error);
        }
        Ok(Removed::Deleted)
    }

    fn persist(&self, entries: &[Entry]) -> Result<()> {
        let file = CustomFile {
            sources: entries
                .iter()
                .filter(|entry| matches!(entry.kind, Kind::Custom))
                .map(|entry| CustomSource {
                    id: entry.id.clone(),
                    name: entry.name.clone(),
                    url: entry.url.to_string(),
                })
                .collect(),
            removed: entries
                .iter()
                .filter(|entry| entry.removed)
                .map(|entry| entry.id.clone())
                .collect(),
        };
        let staged = self.custom_path.with_extension("json.tmp");
        let mut output = File::create(&staged)?;
        output.write_all(&serde_json::to_vec_pretty(&file)?)?;
        output.sync_all()?;
        drop(output);
        fs::rename(&staged, &self.custom_path)?;
        Ok(())
    }
}

fn recent(item: &Article, now: i64) -> bool {
    item.published >= now.saturating_sub(RETENTION_MS) && item.published <= now
}

fn collect(shared: &RwLock<Vec<Entry>>, wake: &Receiver<()>) -> Result<()> {
    let mut full = true;
    let mut next_full = Instant::now();
    loop {
        if full {
            next_full = Instant::now() + INTERVAL;
        }
        // A wake after an add fetches only sources that were never fetched, so
        // dashboard edits cannot force extra requests to existing publishers.
        let targets: Vec<(String, Url, FeedValidators)> = {
            let mut entries = shared.write().map_err(|_| "news cache lock poisoned")?;
            entries
                .iter_mut()
                .filter(|entry| entry.polled() && (full || entry.last_fetch.is_none()))
                .map(|entry| {
                    let validators = std::mem::take(&mut entry.validators);
                    (entry.id.clone(), entry.url.clone(), validators)
                })
                .collect()
        };
        let mut client = FeedClient::new()?;
        let mut budget = RequestBudget::default();
        for (id, url, mut validators) in targets {
            let reply = client.get(&url, &validators, &mut budget.scope());
            let now = now_ms()?;
            let result = match reply {
                Ok(FeedReply::Updated(bytes, next)) => parse(&bytes, &id, None)
                    .map(|items| {
                        validators = next;
                        Some(items)
                    })
                    .map_err(str::to_owned),
                Ok(FeedReply::NotModified) => Ok(None),
                Err(glitch_collect::Error::HttpStatus(code)) => {
                    // Redirects are never followed (a redirect could point at a private host), so say how to fix it.
                    Err(if (300..400).contains(&code) {
                        format!("Publisher HTTP {code}: the feed moved, add its final URL")
                    } else {
                        format!("Publisher HTTP {code}")
                    })
                }
                Err(glitch_collect::Error::RateLimited) => {
                    Err("Publisher rate limit; polling paused".into())
                }
                Err(glitch_collect::Error::ResponseTooLarge) => {
                    Err("Publisher response exceeds 512 KiB".into())
                }
                Err(_) => Err("Publisher request failed or was refused".into()),
            };
            {
                let mut entries = shared.write().map_err(|_| "news cache lock poisoned")?;
                // The source may have been deleted, or deleted and re-added under the
                // same ID, while its request was in flight.
                if let Some(entry) = entries
                    .iter_mut()
                    .find(|entry| !entry.removed && entry.id == id && entry.url == url)
                {
                    entry.validators = validators;
                    entry.articles.retain(|item| recent(item, now));
                    entry.last_fetch = Some(now);
                    entry.status = if result.is_ok() { "ok" } else { "error" };
                    entry.error = match result {
                        Ok(Some(mut items)) => {
                            items.append(&mut entry.articles);
                            items.retain(|item| recent(item, now));
                            items.sort_by_key(|item| std::cmp::Reverse(item.published));
                            let mut seen = HashSet::new();
                            items.retain(|item| seen.insert(item.canonical_link.clone()));
                            items.truncate(MAX_PER_SOURCE);
                            entry.articles = items;
                            None
                        }
                        Ok(None) => None,
                        Err(message) => Some(message),
                    };
                }
            }
            if client.halted() {
                break;
            }
        }
        full = match wake.recv_timeout(next_full.saturating_duration_since(Instant::now())) {
            Ok(()) => {
                while wake.try_recv().is_ok() {}
                Instant::now() >= next_full
            }
            Err(RecvTimeoutError::Timeout) => true,
            Err(RecvTimeoutError::Disconnected) => return Err("news wake channel closed".into()),
        };
    }
}
