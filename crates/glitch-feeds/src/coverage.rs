use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::PathBuf,
};

use serde::{Deserialize, Serialize};

use crate::{
    Result,
    freshness::{MINUTE_MS, Policy},
};

pub(crate) const DAY: i64 = 1440;

#[derive(Clone, Copy)]
pub(crate) struct Period {
    year: i64,
    month: u8,
}

impl Period {
    pub fn parse(input: &str) -> Result<Self> {
        let (year, month) = input.split_once('-').ok_or("expected YYYY-MM")?;
        if year.len() != 4
            || month.len() != 2
            || !input.bytes().all(|c| c.is_ascii_digit() || c == b'-')
        {
            return Err("expected YYYY-MM".into());
        }
        let (year, month) = (year.parse()?, month.parse()?);
        if !(1970..=9999).contains(&year) || !(1..=12).contains(&month) {
            return Err("period out of range".into());
        }
        Ok(Self { year, month })
    }

    pub fn bounds(self) -> (i64, i64) {
        let start = month_start(self.year, self.month);
        (start, start + DAY * days(self.year, self.month))
    }
}

impl std::fmt::Display for Period {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{:04}-{:02}", self.year, self.month)
    }
}

fn days(year: i64, month: u8) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn month_start(year: i64, month: u8) -> i64 {
    let leaps = |y: i64| y / 4 - y / 100 + y / 400;
    DAY * (365 * (year - 1970) + leaps(year - 1) - leaps(1969)
        + (1..month).map(|m| days(year, m)).sum::<i64>())
}

pub(crate) fn date(input: &str) -> Result<i64> {
    let (month, day) = input.rsplit_once('-').ok_or("expected YYYY-MM-DD")?;
    let period = Period::parse(month)?;
    if day.len() != 2 || !day.bytes().all(|c| c.is_ascii_digit()) {
        return Err("expected YYYY-MM-DD".into());
    }
    let day = day.parse::<i64>()?;
    if !(1..=days(period.year, period.month)).contains(&day) {
        return Err("invalid day".into());
    }
    Ok(period.bounds().0 + DAY * (day - 1))
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Dataset {
    Candles,
    Ticks,
    Snapshots,
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Session {
    weekdays: Vec<i64>,
    open_minute: i64,
    close_minute: i64,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Format {
    TimestampRows,
    HyperliquidCandles,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FetcherName {
    Noop,
    CoinbaseCandles,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Feed {
    pub id: String,
    source: String,
    pub venue: String,
    pub instrument: String,
    dataset: Dataset,
    pub interval_minutes: i64,
    #[serde(default = "default_lag")]
    max_lag_intervals: i64,
    #[serde(default = "default_stall")]
    stall_intervals: i64,
    timezone: String,
    pub start: String,
    #[serde(default)]
    session: Vec<Session>,
    archive: Option<PathBuf>,
    format: Option<Format>,
    pub fetcher: Option<FetcherName>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub byte_budget: Option<u64>,
    parent: Option<String>,
}

const fn default_lag() -> i64 {
    2
}
const fn default_stall() -> i64 {
    5
}

impl Feed {
    pub fn policy(&self) -> Policy {
        Policy {
            interval: self.interval_minutes,
            static_archive: self.fetcher.is_none(),
            follows: false,
            max_lag_intervals: self.max_lag_intervals,
            stall_intervals: self.stall_intervals,
        }
    }

    pub fn expected_at(&self, period: Period, now_ms: i64) -> Result<Vec<i64>> {
        let mut buckets = self.expected(period)?;
        if self.is_coinbase() {
            let today = now_ms / MINUTE_MS / DAY * DAY;
            buckets.truncate(buckets.partition_point(|minute| *minute < today));
        }
        Ok(buckets)
    }

    pub fn is_coinbase(&self) -> bool {
        matches!(self.fetcher, Some(FetcherName::CoinbaseCandles))
    }

    pub fn expected(&self, period: Period) -> Result<Vec<i64>> {
        let (start, end) = period.bounds();
        let lower = start.max(date(&self.start)?);
        Ok((lower..end)
            .step_by(usize::try_from(self.interval_minutes)?)
            .filter(|minute| self.in_session(*minute))
            .collect())
    }

    fn in_session(&self, minute: i64) -> bool {
        let time = minute % DAY;
        let weekday = (minute / DAY + 3) % 7 + 1;
        self.session.is_empty()
            || self.session.iter().any(|session| {
                session.weekdays.contains(&weekday)
                    && time >= session.open_minute
                    && time + self.interval_minutes <= session.close_minute
            })
    }

    pub fn read(&self, root: &std::path::Path) -> Result<BTreeSet<i64>> {
        let path = root.join(self.archive.as_ref().ok_or("missing archive")?);
        let file = match fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
            Err(error) => return Err(error.into()),
        };
        let reader = io::BufReader::new(file);
        match self.format.ok_or("missing archive format")? {
            Format::TimestampRows => {
                let rows: Vec<TimestampRow> = serde_json::from_reader(reader)?;
                rows.into_iter()
                    .map(|row| {
                        let minute = row.timestamp_ms / MINUTE_MS;
                        if row.timestamp_ms < 0
                            || (self.dataset == Dataset::Candles
                                && row.timestamp_ms % (MINUTE_MS * self.interval_minutes) != 0)
                        {
                            return Err("invalid archive timestamp".into());
                        }
                        Ok(minute - minute % self.interval_minutes)
                    })
                    .collect()
            }
            Format::HyperliquidCandles => {
                let archive: CandleArchive = serde_json::from_reader(reader)?;
                if archive.schema_version != 1
                    || archive.network != "mainnet"
                    || archive.source != "https://api.hyperliquid.xyz/info"
                    || archive.coin != self.instrument
                    || archive.interval
                        != if self.interval_minutes == 60 {
                            "1h".to_owned()
                        } else {
                            format!("{}m", self.interval_minutes)
                        }
                {
                    return Err("candle archive identity mismatch".into());
                }
                let step = self.interval_minutes * MINUTE_MS;
                archive
                    .candles
                    .into_iter()
                    .map(|row| {
                        if row.start_ms < 0
                            || row.start_ms % step != 0
                            || row.start_ms.checked_add(step) != Some(row.end_ms)
                        {
                            return Err("invalid candle bounds".into());
                        }
                        Ok(row.start_ms / MINUTE_MS)
                    })
                    .collect()
            }
        }
    }
}

#[derive(Deserialize)]
struct TimestampRow {
    timestamp_ms: i64,
}

#[derive(Deserialize)]
struct CandleArchive {
    schema_version: u32,
    network: String,
    source: String,
    coin: String,
    interval: String,
    candles: Vec<CandleBounds>,
}

#[derive(Deserialize)]
struct CandleBounds {
    start_ms: i64,
    end_ms: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Declaration {
    feeds: Vec<Feed>,
}

pub(crate) fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 80
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub(crate) struct Registry(pub BTreeMap<String, Feed>);

impl Registry {
    pub fn parse(raw: &str) -> Result<Self> {
        let mut registry = BTreeMap::new();
        for feed in toml::from_str::<Declaration>(raw)?.feeds {
            date(&feed.start)?;
            if !valid_id(&feed.id)
                || feed.source.is_empty()
                || !valid_id(&feed.venue)
                || feed.instrument.is_empty()
                || feed.timezone != "UTC"
                || !(1..=1440).contains(&feed.max_lag_intervals)
                || !(feed.max_lag_intervals..=1440).contains(&feed.stall_intervals)
                || !(1..=DAY).contains(&feed.interval_minutes)
                || DAY % feed.interval_minutes != 0
                || feed.session.iter().any(|s| {
                    s.weekdays.is_empty()
                        || s.weekdays.iter().any(|d| !(1..=7).contains(d))
                        || s.open_minute < 0
                        || s.close_minute > DAY
                        || s.open_minute >= s.close_minute
                        || s.open_minute % feed.interval_minutes != 0
                        || s.close_minute % feed.interval_minutes != 0
                })
            {
                return Err(format!("invalid feed: {}", feed.id).into());
            }
            if feed.is_coinbase() {
                let product = feed
                    .instrument
                    .parse::<glitch_collect::coinbase::Product>()?;
                if feed.venue != "coinbase"
                    || feed.source != "coinbase-exchange"
                    || feed.dataset != Dataset::Candles
                    || !matches!(feed.interval_minutes, 1 | 60)
                    || !feed.session.is_empty()
                    || feed.byte_budget.is_none_or(|bytes| bytes == 0)
                    || feed.start.as_str() < "2020-01-01"
                    || product == glitch_collect::coinbase::Product::Sol
                {
                    return Err(format!("invalid Coinbase feed: {}", feed.id).into());
                }
            } else if feed.byte_budget.is_some() {
                return Err("byte_budget requires a real fetcher".into());
            }
            match (&feed.parent, &feed.archive, feed.format, feed.fetcher) {
                (Some(_), None, None, None)
                | (None, None, None, Some(FetcherName::CoinbaseCandles)) => {}
                (None, Some(path), Some(format), _)
                    if !path.as_os_str().is_empty()
                        && path
                            .components()
                            .all(|part| matches!(part, std::path::Component::Normal(_)))
                        && !feed.is_coinbase()
                        && (!matches!(format, Format::HyperliquidCandles)
                            || feed.dataset == Dataset::Candles) => {}
                _ => return Err(format!("invalid archive or parent: {}", feed.id).into()),
            }
            if registry.insert(feed.id.clone(), feed).is_some() {
                return Err("duplicate feed ID".into());
            }
        }
        for feed in registry.values() {
            if let Some(parent) = &feed.parent {
                let parent = registry.get(parent).ok_or("unknown parent")?;
                if feed.venue != parent.venue
                    || parent.is_coinbase()
                    || feed.source != parent.source
                    || feed.instrument != parent.instrument
                    || feed.dataset != parent.dataset
                    || feed.session != parent.session
                    || feed.start < parent.start
                    || feed.interval_minutes <= parent.interval_minutes
                    || feed.interval_minutes % parent.interval_minutes != 0
                {
                    return Err(format!("incompatible parent: {}", feed.id).into());
                }
            }
        }
        Ok(Self(registry))
    }

    pub fn coverage(
        &self,
        id: &str,
        period: Period,
        now_ms: i64,
        read: impl FnOnce(&Feed) -> Result<BTreeSet<i64>>,
    ) -> Result<ArchiveCoverage> {
        let feed = self.0.get(id).ok_or("unknown feed")?;
        let expected = feed.expected(period)?;
        let mut archive = feed;
        while let Some(parent) = &archive.parent {
            archive = self.0.get(parent).ok_or("unknown parent")?;
        }
        let evidence = read(archive)?;
        let step = usize::try_from(archive.interval_minutes)?;
        let complete = |minute| {
            (minute..minute + feed.interval_minutes)
                .step_by(step)
                .all(|part| evidence.contains(&part))
        };
        let (covered, gaps) = expected
            .iter()
            .copied()
            .partition(|minute| complete(*minute));
        let since = date(&feed.start)?;
        let mut clock_skew = false;
        let mut latest = None;
        let mut previous = None;
        for minute in evidence.iter().rev() {
            let start = minute - minute % feed.interval_minutes;
            if start < since {
                break;
            }
            if previous == Some(start) || !feed.in_session(start) {
                continue;
            }
            previous = Some(start);
            let close = (start + feed.interval_minutes).checked_mul(MINUTE_MS);
            match close {
                Some(close) if close <= now_ms && complete(start) => {
                    latest = Some(close);
                    break;
                }
                Some(close) if close <= now_ms => {}
                _ if minute.saturating_mul(MINUTE_MS) <= now_ms
                    && feed.dataset != Dataset::Candles => {}
                _ => clock_skew = true,
            }
        }
        Ok(ArchiveCoverage {
            buckets: Buckets {
                expected,
                covered,
                gaps,
            },
            latest,
            clock_skew,
        })
    }
}

#[derive(Serialize)]
pub(crate) struct Buckets {
    pub expected: Vec<i64>,
    pub covered: Vec<i64>,
    pub gaps: Vec<i64>,
}

pub(crate) struct ArchiveCoverage {
    pub buckets: Buckets,
    pub latest: Option<i64>,
    pub clock_skew: bool,
}
