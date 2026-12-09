use std::{
    collections::HashSet,
    fs::File,
    io::Read,
    sync::{Arc, RwLock},
    thread,
    time::Duration,
};

use glitch_collect::{FeedClient, FeedReply, FeedValidators, RequestBudget, valid_feed_url};
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use super::{Article, parse};
use crate::{Result, http::now_ms};

const RETENTION_MS: i64 = 14 * 86_400_000;
const MAX_PER_SOURCE: usize = 200;
const MAX_CONFIG_BYTES: u64 = 32 * 1024;
const INTERVAL: Duration = Duration::from_secs(900);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    sources: Vec<Source>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    id: String,
    name: String,
    url: String,
    terms: String,
    enabled: bool,
}

#[derive(Default)]
struct State {
    articles: Vec<Article>,
    last_fetch: Option<i64>,
    status: &'static str,
    error: Option<String>,
}

pub(crate) struct LiveNews {
    state: Arc<RwLock<Vec<(Source, State)>>>,
}

impl LiveNews {
    pub(crate) fn from_env(mock: bool) -> Result<Option<Self>> {
        if mock {
            return Ok(None);
        }
        let Some(path) = std::env::var_os("GLITCH_NEWS_CONFIG") else {
            return Ok(None);
        };
        let mut contents = String::new();
        File::open(path)?
            .take(MAX_CONFIG_BYTES + 1)
            .read_to_string(&mut contents)?;
        if contents.len() as u64 > MAX_CONFIG_BYTES {
            return Err("news source configuration exceeds 32 KiB".into());
        }
        let config: Config = toml::from_str(&contents)?;
        let mut ids = HashSet::new();
        if config.sources.len() > 16
            || config.sources.iter().any(|source| {
                !crate::coverage::valid_id(&source.id)
                    || !ids.insert(&source.id)
                    || source.name.trim().is_empty()
                    || source.name.len() > 120
                    || source.url.len() > 2048
                    || !Url::parse(&source.url).is_ok_and(|url| valid_feed_url(&url))
                    || !Url::parse(&source.terms).is_ok_and(|url| url.scheme() == "https")
            })
        {
            return Err("invalid or duplicate news source configuration".into());
        }
        let enabled: Vec<_> = config
            .sources
            .iter()
            .enumerate()
            .filter(|(_, source)| source.enabled)
            .map(|(index, source)| {
                Ok((
                    index,
                    source.id.clone(),
                    Url::parse(&source.url)?,
                    FeedValidators::default(),
                ))
            })
            .collect::<Result<_>>()?;
        let state = Arc::new(RwLock::new(
            config
                .sources
                .into_iter()
                .map(|source| {
                    let status = if source.enabled {
                        "pending"
                    } else {
                        "disabled"
                    };
                    (
                        source,
                        State {
                            status,
                            ..State::default()
                        },
                    )
                })
                .collect(),
        ));
        if !enabled.is_empty() {
            let shared = Arc::clone(&state);
            drop(
                thread::Builder::new()
                    .name("crypto-news".into())
                    .spawn(move || {
                        if let Err(error) = collect(&shared, enabled) {
                            eprintln!("news poller stopped: {error}");
                        }
                    })?,
            );
        }
        Ok(Some(Self { state }))
    }

    pub(super) fn snapshot(&self, now: i64) -> (Vec<Article>, Vec<Value>) {
        let state = self
            .state
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut items = Vec::new();
        let mut sources = Vec::new();
        for (source, status) in state.iter() {
            items.extend(
                status
                    .articles
                    .iter()
                    .filter(|item| recent(item, now))
                    .cloned(),
            );
            sources.push(
                json!({"id": source.id, "name": source.name, "status": status.status,
                "last_fetch": status.last_fetch, "error": status.error, "terms": source.terms}),
            );
        }
        (items, sources)
    }
}

fn recent(item: &Article, now: i64) -> bool {
    item.published >= now.saturating_sub(RETENTION_MS) && item.published <= now
}

fn collect(
    shared: &RwLock<Vec<(Source, State)>>,
    mut enabled: Vec<(usize, String, Url, FeedValidators)>,
) -> Result<()> {
    loop {
        let mut client = FeedClient::new()?;
        let mut budget = RequestBudget::default();
        for (index, id, url, validators) in &mut enabled {
            let reply = client.get(url, validators, &mut budget.scope());
            let now = now_ms()?;
            let result = match reply {
                Ok(FeedReply::Updated(bytes, next)) => parse(&bytes, id, None)
                    .map(|items| {
                        *validators = next;
                        Some(items)
                    })
                    .map_err(str::to_owned),
                Ok(FeedReply::NotModified) => Ok(None),
                Err(glitch_collect::Error::HttpStatus(code)) => {
                    Err(format!("Publisher HTTP {code}"))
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
                let mut state = shared.write().map_err(|_| "news cache lock poisoned")?;
                let (_, state) = state.get_mut(*index).ok_or("missing news source state")?;
                state.articles.retain(|item| recent(item, now));
                state.last_fetch = Some(now);
                state.status = if result.is_ok() { "ok" } else { "error" };
                state.error = match result {
                    Ok(Some(mut items)) => {
                        items.append(&mut state.articles);
                        items.retain(|item| recent(item, now));
                        items.sort_by(|left, right| right.published.cmp(&left.published));
                        let mut seen = HashSet::new();
                        items.retain(|item| seen.insert(item.canonical_link.clone()));
                        items.truncate(MAX_PER_SOURCE);
                        state.articles = items;
                        None
                    }
                    Ok(None) => None,
                    Err(message) => Some(message),
                };
            }
            if client.halted() {
                break;
            }
        }
        thread::sleep(INTERVAL);
    }
}
