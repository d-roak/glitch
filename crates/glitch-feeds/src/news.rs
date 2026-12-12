//! Bounded crypto headlines. Only feed metadata reaches the dashboard.
use std::collections::{BTreeMap, HashSet};

mod live;
pub(crate) use live::LiveNews;
use live::{Added, MAX_CUSTOM, Removed, valid_custom};

use quick_xml::{Reader, XmlVersion, events::Event};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::{
    OffsetDateTime,
    format_description::well_known::{Rfc2822, Rfc3339},
};
use url::Url;

use crate::http::{Response, error};

const ASSETS: &[(&str, &[&str])] = &[
    ("BTC", &["bitcoin", "btc"]),
    ("ETH", &["ethereum", "ether", "eth"]),
    ("SOL", &["solana", "sol"]),
    ("HYPE", &["hyperliquid", "hype"]),
];
// Temporary adapter for the Companies slice's crypto company IDs.
const COMPANIES: &[(&str, &[&str])] = &[("coinbase", &["coinbase"]), ("kraken", &["kraken"])];

#[derive(Clone, Serialize)]
struct Article {
    title: String,
    link: String,
    #[serde(skip)]
    canonical_link: String,
    source: String,
    published: i64,
    author: String,
    excerpt: String,
    assets: Vec<&'static str>,
    companies: Vec<&'static str>,
}

#[derive(Default)]
struct Entry {
    title: String,
    link: String,
    published: String,
    updated: String,
    author: String,
    excerpt: String,
}

fn plain(value: &str, limit: usize) -> String {
    // Feed descriptions frequently contain HTML encoded as XML text or CDATA.
    // Drop markup conservatively. React also escapes every displayed string.
    let mut tag = false;
    let stripped: String = value
        .chars()
        .filter_map(|ch| match ch {
            '<' => {
                tag = true;
                None
            }
            '>' => {
                tag = false;
                Some(' ')
            }
            _ if tag || (ch.is_control() && !ch.is_whitespace()) => None,
            _ => Some(ch),
        })
        .collect();
    stripped
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(limit)
        .collect()
}

fn words(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

fn tags(text: &str, aliases: &'static [(&'static str, &[&str])]) -> Vec<&'static str> {
    aliases
        .iter()
        .filter(|(_, names)| {
            words(text).any(|word| names.iter().any(|name| word.eq_ignore_ascii_case(name)))
        })
        .map(|(id, _)| *id)
        .collect()
}

fn https(value: &str) -> Option<Url> {
    let url = Url::parse(value.trim()).ok()?;
    (url.scheme() == "https"
        && url.host().is_some()
        && url.username().is_empty()
        && url.password().is_none())
    .then_some(url)
}

impl Entry {
    fn article(self, source: &str, relative_to: Option<i64>) -> Option<Article> {
        let title = plain(&self.title, 240);
        let excerpt = plain(&self.excerpt, 280);
        let mut link = https(&self.link)?;
        link.set_fragment(None);
        let mut canonical_link = link.clone();
        let query: Vec<_> = link
            .query_pairs()
            .filter(|(key, _)| {
                !key.starts_with("utm_") && !matches!(key.as_ref(), "fbclid" | "gclid")
            })
            .collect();
        if query.len() != link.query_pairs().count() {
            canonical_link.set_query(None);
            if !query.is_empty() {
                canonical_link.query_pairs_mut().extend_pairs(query);
            }
        }
        let date = if self.published.trim().is_empty() {
            self.updated.trim()
        } else {
            self.published.trim()
        };
        let date = OffsetDateTime::parse(date, &Rfc3339)
            .or_else(|_| OffsetDateTime::parse(date, &Rfc2822))
            .ok()?;
        let published = i64::try_from(date.unix_timestamp_nanos().div_euclid(1_000_000)).ok()?;
        if title.is_empty() || link.as_str().len() > 2048 {
            return None;
        }
        let text = format!("{title} {excerpt}");
        let assets = tags(&text, ASSETS);
        if assets.is_empty() {
            return None;
        }
        Some(Article {
            title,
            excerpt,
            link: link.into(),
            canonical_link: canonical_link.into(),
            source: source.into(),
            published: relative_to.map_or(published, |now| now + published),
            author: plain(&self.author, 120),
            assets,
            companies: tags(&text, COMPANIES),
        })
    }
}

fn parse(
    bytes: &[u8],
    source: &str,
    relative_to: Option<i64>,
) -> Result<Vec<Article>, &'static str> {
    let mut reader = Reader::from_reader(bytes);
    let mut stack = Vec::new();
    let mut entry = None;
    let mut articles = Vec::new();
    let mut root = false;
    loop {
        match reader.read_event().map_err(|_| "invalid feed XML")? {
            Event::Start(node) => {
                if stack.len() >= 32 {
                    return Err("feed XML is too deeply nested");
                }
                let name = node.local_name().as_ref().to_vec();
                if stack.is_empty() {
                    if root || !matches!(name.as_slice(), b"rss" | b"feed") {
                        return Err("unsupported feed root");
                    }
                    root = true;
                }
                if matches!((stack.as_slice(), name.as_slice()),
                    ([rss, channel], b"item") if rss == b"rss" && channel == b"channel")
                    || matches!((stack.as_slice(), name.as_slice()), ([feed], b"entry") if feed == b"feed")
                {
                    entry = Some(Entry::default());
                }
                read_link(&reader, &node, &stack, entry.as_mut())?;
                stack.push(name);
            }
            Event::Empty(node) => read_link(&reader, &node, &stack, entry.as_mut())?,
            Event::End(_) => {
                if matches!(
                    (stack.pop().as_deref(), stack.len()),
                    (Some(b"item"), 2) | (Some(b"entry"), 1)
                ) && let Some(item) = entry
                    .take()
                    .and_then(|item| item.article(source, relative_to))
                {
                    articles.push(item);
                }
            }
            Event::Text(text) => {
                if let Some(field) = field(&stack, entry.as_mut()) {
                    field.push_str(&text.decode().map_err(|_| "invalid feed text")?);
                }
            }
            Event::CData(text) => {
                if let Some(field) = field(&stack, entry.as_mut()) {
                    field.push_str(&text.decode().map_err(|_| "invalid feed text")?);
                }
            }
            Event::GeneralRef(reference) => {
                if let Some(field) = field(&stack, entry.as_mut()) {
                    let name = reference.decode().map_err(|_| "invalid feed reference")?;
                    let raw = format!("&{name};");
                    let decoded =
                        quick_xml::escape::unescape(&raw).map_err(|_| "invalid feed reference")?;
                    field.push_str(&decoded);
                }
            }
            Event::DocType(_) => return Err("feed document types are refused"),
            Event::Eof => break,
            _ => {}
        }
    }
    if !root || !stack.is_empty() {
        return Err("incomplete feed XML");
    }
    Ok(articles)
}

fn field<'a>(stack: &[Vec<u8>], entry: Option<&'a mut Entry>) -> Option<&'a mut String> {
    let item = entry?;
    let (name, parent) = stack.split_last()?;
    match (parent, name.as_slice()) {
        ([.., kind], b"title") if kind == b"item" || kind == b"entry" => Some(&mut item.title),
        ([.., kind], b"pubDate" | b"date") if kind == b"item" => Some(&mut item.published),
        ([.., kind], b"published") if kind == b"entry" => Some(&mut item.published),
        ([.., kind], b"updated") if kind == b"entry" => Some(&mut item.updated),
        ([.., kind], b"link") if kind == b"item" => Some(&mut item.link),
        ([.., kind], b"author" | b"creator") if kind == b"item" => Some(&mut item.author),
        ([.., kind, author], b"name") if kind == b"entry" && author == b"author" => {
            Some(&mut item.author)
        }
        ([.., kind], b"description" | b"summary") if kind == b"item" || kind == b"entry" => {
            Some(&mut item.excerpt)
        }
        _ => None,
    }
}

fn read_link(
    reader: &Reader<&[u8]>,
    node: &quick_xml::events::BytesStart<'_>,
    stack: &[Vec<u8>],
    entry: Option<&mut Entry>,
) -> Result<(), &'static str> {
    if let Some(item) = entry
        && stack.last().is_some_and(|kind| kind == b"entry")
        && node.local_name().as_ref() == b"link"
        && item.link.is_empty()
    {
        let mut alternate = true;
        let mut href = None;
        for attribute in node.attributes() {
            let attribute = attribute.map_err(|_| "invalid feed attribute")?;
            let value = attribute
                .decoded_and_normalized_value(XmlVersion::Implicit1_0, reader.decoder())
                .map_err(|_| "invalid feed attribute")?;
            match attribute.key.as_ref() {
                b"rel" => alternate = value == "alternate",
                b"href" => href = Some(value.into_owned()),
                _ => {}
            }
        }
        if alternate && let Some(href) = href {
            item.link = href;
        }
    }
    Ok(())
}

pub(crate) fn route(
    mock: bool,
    live: Option<&LiveNews>,
    path: &str,
    query: &str,
    now: i64,
) -> Response {
    let mut items = Vec::new();
    let mut sources = Vec::new();
    if mock {
        // Fixture dates are offsets from today's UTC midnight.
        let midnight = now.div_euclid(86_400_000) * 86_400_000;
        for (id, name, bytes) in [
            (
                "mock-wire",
                "Example Crypto Wire",
                include_bytes!("news/rss.xml").as_slice(),
            ),
            (
                "mock-protocol",
                "Example Protocol Blog",
                include_bytes!("news/atom.xml").as_slice(),
            ),
        ] {
            match parse(bytes, id, Some(midnight)) {
                Ok(parsed) => {
                    items.extend(parsed);
                    sources.push(json!({"id": id, "name": name, "status": "ok", "last_fetch": now, "error": null, "terms": null, "custom": false}));
                }
                Err(message) => return error(500, message),
            }
        }
    }
    if let Some(live) = live {
        (items, sources) = live.snapshot(now);
    }
    if path == "/api/news/sources" {
        return if query.is_empty() {
            (200, json!({"sources": sources, "mock": mock}))
        } else {
            error(400, "unexpected source query")
        };
    }
    if path != "/api/news" {
        return error(404, "unknown news route");
    }
    let mut filters = BTreeMap::new();
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        if !matches!(
            key.as_ref(),
            "asset" | "company" | "source" | "q" | "before"
        ) || value.len() > if key == "before" { 2070 } else { 240 }
            || filters
                .insert(key.into_owned(), value.into_owned())
                .is_some()
        {
            return error(400, "invalid news query");
        }
    }
    let get = |key| filters.get(key).map_or("", String::as_str);
    let cursor = get("before");
    let (time, link) = cursor.split_once(' ').unwrap_or((cursor, ""));
    let before = if time.is_empty() && cursor.is_empty() {
        i64::MAX
    } else {
        match time.parse::<i64>() {
            Ok(time) => time,
            Err(_) => return error(400, "invalid news page cursor"),
        }
    };
    if !get("asset").is_empty() && !ASSETS.iter().any(|(id, _)| *id == get("asset")) {
        return error(400, "unknown crypto news asset");
    }
    let term = get("q").to_lowercase();
    items.sort_by(|left, right| {
        right
            .published
            .cmp(&left.published)
            .then(left.link.cmp(&right.link))
    });
    let mut seen = HashSet::new();
    items.retain(|item| seen.insert(item.canonical_link.clone()));
    items.retain(|item| {
        (item.published < before
            || (item.published == before && !link.is_empty() && item.link.as_str() > link))
            && (get("asset").is_empty() || item.assets.contains(&get("asset")))
            && (get("company").is_empty() || item.companies.contains(&get("company")))
            && (get("source").is_empty() || item.source == get("source"))
            && (term.is_empty()
                || item.title.to_lowercase().contains(&term)
                || item.excerpt.to_lowercase().contains(&term))
    });
    let next_before = items
        .get(49)
        .filter(|_| items.len() > 50)
        .map(|item| format!("{} {}", item.published, item.link));
    items.truncate(50);
    (
        200,
        json!({"items":items, "sources": sources, "assets": ASSETS.iter().map(|(id, _)| id).collect::<Vec<_>>(),
        "companies": COMPANIES.iter().map(|(id, _)| id).collect::<Vec<_>>(), "next_before": next_before, "as_of": now, "mock": mock}),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewSource {
    name: String,
    url: String,
}

/// `POST /api/news/sources` and `DELETE /api/news/sources/<id>`. The caller has
/// already checked Host and Origin, so these writes are CSRF-safe.
pub(crate) fn change(
    live: Option<&LiveNews>,
    method: &str,
    path: &str,
    query: &str,
    json: bool,
    body: &[u8],
) -> crate::Result<Response> {
    let id = path.strip_prefix("/api/news/sources/");
    match (method, path, id) {
        ("POST", "/api/news/sources", _) => {
            if !query.is_empty() {
                return Ok(error(400, "unexpected query"));
            }
            if !json {
                return Ok(error(415, "expected application/json"));
            }
            let Ok(input) = serde_json::from_slice::<NewSource>(body) else {
                return Ok(error(400, "expected only name and url strings"));
            };
            let Some((name, url)) = valid_custom(&input.name, &input.url) else {
                return Ok(error(
                    400,
                    "expected a name of 1 to 120 bytes and a public HTTPS feed URL of at most 2048 bytes",
                ));
            };
            let Some(live) = live else {
                return Ok(error(409, "custom feeds need live news"));
            };
            Ok(match live.add(name, url)? {
                Added::Created(source) => (201, json!({"source": source})),
                Added::DuplicateUrl => error(409, "feed URL is already a news source"),
                Added::Full => error(
                    409,
                    &format!("custom news feeds are limited to {MAX_CUSTOM}"),
                ),
            })
        }
        ("DELETE", _, Some(id)) => {
            if !query.is_empty() || !body.is_empty() {
                return Ok(error(400, "expected no query or body"));
            }
            let Some(live) = live else {
                return Ok(error(409, "custom feeds need live news"));
            };
            if !crate::coverage::valid_id(id) {
                return Ok(error(404, "unknown news source"));
            }
            Ok(match live.remove(id)? {
                Removed::Deleted => (200, json!({"deleted": true})),
                Removed::Missing => error(404, "unknown news source"),
            })
        }
        _ => Ok(error(405, "news routes are read-only")),
    }
}

#[cfg(test)]
#[path = "news_test.rs"]
mod tests;
