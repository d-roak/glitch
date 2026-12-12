use serde::Serialize;
use serde_json::json;

use super::{Archive, HOUR_MS};
use crate::{
    Result,
    coverage::{AssetClass, Feed},
    freshness::MINUTE_MS,
    http::{Api, Response},
};

const HOUR: i64 = 60;
const DEFAULT_HOURS: i64 = 48;
pub(super) fn select(feed: &Feed) -> Option<Archive> {
    Some(Archive {
        path: feed.hourly_backtest_archive()?.to_owned(),
        instrument: feed.instrument.clone(),
    })
}

fn ranges(spans: impl IntoIterator<Item = (i64, i64)>) -> Vec<(i64, i64)> {
    let mut spans: Vec<_> = spans.into_iter().collect();
    spans.sort_unstable();
    let mut merged: Vec<(i64, i64)> = Vec::new();
    for (start, end) in spans {
        if let Some((_, previous_end)) = merged.last_mut()
            && start <= *previous_end
        {
            *previous_end = (*previous_end).max(end);
        } else {
            merged.push((start, end));
        }
    }
    merged.retain(|(start, end)| end - start >= 2 * HOUR);
    merged
}

#[derive(Serialize)]
struct CatalogEntry<'a> {
    id: &'a str,
    #[serde(rename = "class")]
    asset_class: AssetClass,
    ranges: Vec<[i64; 2]>,
    start: i64,
    end: i64,
}

pub(crate) fn catalog(api: &Api) -> Result<Response> {
    let mut archives = Vec::new();
    let catalog = api.queue.dataset_catalog()?;
    for feed in api.registry.0.values() {
        if catalog.get(&feed.id).is_some_and(|entry| entry.hidden) || select(feed).is_none() {
            continue;
        }
        let Ok(evidence) = feed.read(&api.root) else {
            continue;
        };
        let coverage = ranges(
            evidence
                .buckets
                .into_iter()
                .map(|minute| (minute, minute + HOUR)),
        );
        let Some(&(start, end)) = coverage
            .iter()
            .rev()
            .find(|(start, end)| end - start >= DEFAULT_HOURS * HOUR)
            .or_else(|| coverage.iter().max_by_key(|(start, end)| end - start))
        else {
            continue;
        };
        archives.push(CatalogEntry {
            id: &feed.id,
            asset_class: feed.asset_class,
            ranges: coverage
                .into_iter()
                .map(|(start, end)| [start * MINUTE_MS, end * MINUTE_MS])
                .collect(),
            start: start.max(end - DEFAULT_HOURS * HOUR) * MINUTE_MS,
            end: end * MINUTE_MS,
        });
    }
    archives.sort_by(|a, b| {
        // Prefer a complete warm-up with recent data, then sort by stable dataset ID.
        let key = |entry: &CatalogEntry<'_>| {
            (
                entry.end - entry.start == DEFAULT_HOURS * HOUR_MS,
                entry.end,
            )
        };
        key(b).cmp(&key(a)).then_with(|| a.id.cmp(b.id))
    });
    Ok((200, json!({"archives": archives})))
}
