//! Server-side presentation of the feed API. The reader is supplied by the
//! host, so rendering never opens a socket or starts a fetcher.

use std::{collections::BTreeMap, fmt::Write as _};

use serde::Deserialize;

use super::{
    freshness::{self, Freshness},
    html_text, page_in,
};

/// Read a local feed API response for a relative GET target.
/// Return `None` for a missing resource and an error for a failed read.
pub trait FeedReader {
    fn get(&self, target: &str) -> Result<Option<String>, String>;
}

impl<F: Fn(&str) -> Result<Option<String>, String>> FeedReader for F {
    fn get(&self, target: &str) -> Result<Option<String>, String> {
        self(target)
    }
}

#[derive(Deserialize)]
struct FeedDefinition {
    id: String,
    venue: String,
    source: String,
    instrument: String,
    dataset: String,
    #[serde(rename = "interval_minutes", deserialize_with = "interval_label")]
    interval: String,
    fetcher: Option<String>,
}

fn interval_label<'de, D: serde::Deserializer<'de>>(input: D) -> Result<String, D::Error> {
    let minutes = u64::deserialize(input)?;
    Ok(if minutes > 0 && minutes.is_multiple_of(60) {
        format!("{}h", minutes / 60)
    } else {
        format!("{minutes}m")
    })
}

#[derive(Deserialize)]
struct Feed {
    feed: FeedDefinition,
    covered_count: Option<u64>,
    expected_count: Option<u64>,
    status: Status,
    reason: Option<String>,
    error: Option<String>,
    #[serde(default)]
    stale: bool,
    #[serde(default)]
    retention_limited: bool,
    #[serde(skip)]
    freshness: Freshness,
}

#[derive(Deserialize)]
struct FeedList {
    feeds: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct Jobs {
    jobs: Vec<Job>,
}

#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Status {
    Complete,
    Partial,
    Empty,
    Syncing,
    Failed,
    NoFetcher,
}

#[derive(Deserialize)]
struct Job {
    #[serde(rename = "feed")]
    feed_id: String,
    period: String,
    state: JobState,
    #[serde(rename = "buckets_done")]
    done: u64,
    #[serde(rename = "buckets_total")]
    total: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum JobState {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
}

impl JobState {
    fn active(&self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }
}

#[derive(Debug)]
pub struct DashboardError {
    pub status: &'static str,
    pub message: String,
}

impl DashboardError {
    fn query(message: &str) -> Self {
        Self {
            status: "400 Bad Request",
            message: message.into(),
        }
    }

    fn api(message: impl Into<String>) -> Self {
        Self {
            status: "502 Bad Gateway",
            message: message.into(),
        }
    }
}

impl From<std::fmt::Error> for DashboardError {
    fn from(error: std::fmt::Error) -> Self {
        Self::api(error.to_string())
    }
}

/// Render server-side HTML for a dashboard GET target.
/// The host serves the companion JSON API on the same origin.
pub fn render_route(
    target: &str,
    reader: &dyn FeedReader,
) -> Result<Option<String>, DashboardError> {
    render(target, reader, false)
}

pub(super) fn render_demo(target: &str) -> Result<Option<String>, DashboardError> {
    render(target, &demo_get, true)
}

fn demo_get(target: &str) -> Result<Option<String>, String> {
    let path = target.split('?').next().unwrap_or_default();
    Ok(match path {
        "/api/feeds" => Some(include_str!("fixtures/feeds.json").to_owned()),
        "/api/jobs" => Some(include_str!("fixtures/jobs.json").to_owned()),
        "/api/health" => Some(include_str!("fixtures/health.json").to_owned()),
        _ => None,
    })
}

fn render(
    target: &str,
    reader: &dyn FeedReader,
    demo: bool,
) -> Result<Option<String>, DashboardError> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != "/feeds" {
        return Ok(None);
    }
    let params = Params::parse(query)?;
    let period = params.period()?;
    let FeedList { feeds } = read(reader, &format!("/api/feeds?period={period}"))?;
    let feeds = feeds
        .iter()
        .map(decode_feed)
        .collect::<Result<Vec<_>, _>>()?;
    let Jobs { jobs } = read(reader, "/api/jobs")?;
    let demo_notice = if demo {
        "<p class=\"demo-notice\"><strong class=\"badge stale\">DEMO DATA</strong> Synthetic coverage and latency. Sync simulates a request.</p>"
    } else {
        ""
    };
    let body = format!(
        "{demo_notice}<p id=\"message\" role=\"status\"></p><p id=\"error\" class=\"error\" role=\"alert\"></p><p id=\"poll-error\" class=\"error\" role=\"alert\"></p>\
         <div id=\"results\" data-demo=\"{demo}\"><div id=\"health\">{}</div>{}</div><script>{}</script>",
        freshness::health_banner(reader),
        feed_list(&feeds, &jobs, &params, &period, demo)?,
        include_str!("feeds.js")
    );
    Ok(Some(page_in("Feeds", "Data feeds", &body)))
}

fn decode_feed(value: &serde_json::Value) -> Result<Feed, DashboardError> {
    let parse_error = |error| DashboardError::api(format!("Invalid feed API response: {error}"));
    let mut feed = Feed::deserialize(value).map_err(parse_error)?;
    feed.freshness = Freshness::deserialize(value).map_err(parse_error)?;
    Ok(feed)
}

pub(super) fn read<T: serde::de::DeserializeOwned>(
    reader: &dyn FeedReader,
    target: &str,
) -> Result<T, DashboardError> {
    let json = reader
        .get(target)
        .map_err(DashboardError::api)?
        .ok_or_else(|| DashboardError {
            status: "404 Not Found",
            message: "Feed resource was not found".into(),
        })?;
    serde_json::from_str(&json)
        .map_err(|error| DashboardError::api(format!("Invalid feed API response: {error}")))
}

#[derive(Default)]
struct Params(BTreeMap<String, String>);

impl Params {
    fn parse(query: &str) -> Result<Self, DashboardError> {
        let mut fields = BTreeMap::new();
        for field in query.split('&').filter(|field| !field.is_empty()) {
            let (key, value) = field
                .split_once('=')
                .ok_or_else(|| DashboardError::query("Invalid query parameter"))?;
            if !matches!(
                key,
                "preset" | "month" | "from" | "to" | "venue" | "instrument" | "interval" | "status"
            ) || fields.insert(key.into(), decode(value)?).is_some()
            {
                return Err(DashboardError::query(
                    "Unknown or duplicate query parameter",
                ));
            }
        }
        Ok(Self(fields))
    }

    fn get(&self, key: &str) -> &str {
        self.0.get(key).map_or("", String::as_str)
    }

    fn period(&self) -> Result<String, DashboardError> {
        let (from, to) = (self.get("from"), self.get("to"));
        if from.is_empty() && to.is_empty() {
            return match self.get("preset") {
                "" | "30d" => Ok("30d".into()),
                "ytd" => Ok("ytd".into()),
                "all" => Ok("all".into()),
                "month" if valid_date(&format!("{}-01", self.get("month"))) => {
                    Ok(self.get("month").into())
                }
                "month" => Err(DashboardError::query("Choose a valid UTC calendar month")),
                _ => Err(DashboardError::query("Unknown period preset")),
            };
        }
        if valid_date(from) && valid_date(to) && from <= to {
            Ok(format!("{from}..{to}"))
        } else {
            Err(DashboardError::query(
                "Choose valid from and to dates in chronological order",
            ))
        }
    }
}

fn decode(value: &str) -> Result<String, DashboardError> {
    let mut output = Vec::new();
    let mut bytes = value.bytes();
    while let Some(byte) = bytes.next() {
        output.push(match byte {
            b'+' => b' ',
            b'%' => {
                let hex = |byte: Option<u8>| {
                    byte.and_then(|byte| char::from(byte).to_digit(16))
                        .and_then(|digit| u8::try_from(digit).ok())
                };
                let (Some(hi), Some(lo)) = (hex(bytes.next()), hex(bytes.next())) else {
                    return Err(DashboardError::query("Invalid query encoding"));
                };
                hi * 16 + lo
            }
            _ => byte,
        });
    }
    String::from_utf8(output).map_err(|_| DashboardError::query("Invalid query encoding"))
}

fn valid_date(value: &str) -> bool {
    if value.len() != 10
        || !value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-')
    {
        return false;
    }
    let mut fields = value.split('-');
    let (Some(year), Some(month), Some(day), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return false;
    };
    if (year.len(), month.len(), day.len()) != (4, 2, 2) {
        return false;
    }
    let (Ok(year), Ok(month), Ok(day)) =
        (year.parse::<u16>(), month.parse::<u8>(), day.parse::<u8>())
    else {
        return false;
    };
    let max_day = match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => return false,
    };
    year > 0 && (1..=max_day).contains(&day)
}

pub(super) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn percent(done: u64, total: u64) -> u128 {
    u128::from(done.min(total)) * 100 / u128::from(total.max(1))
}

fn status(feed: &Feed, job: Option<&Job>) -> (&'static str, String) {
    match feed.status {
        Status::Complete => ("completed", "completed".into()),
        Status::Partial => ("partial", "partial".into()),
        Status::Empty => ("not-synced", "not synced".into()),
        Status::Syncing => (
            "syncing",
            job.map_or_else(
                || "syncing".into(),
                |job| format!("syncing {} %", percent(job.done, job.total)),
            ),
        ),
        Status::Failed => ("failed", "failed".into()),
        Status::NoFetcher => ("no-fetcher", "no fetcher".into()),
    }
}

fn period_label(period: &str) -> String {
    match period {
        "30d" => "Last 30 days".into(),
        "ytd" => "Year to date".into(),
        "all" => "Since inception".into(),
        _ => period.replace("..", " – "),
    }
}

fn select<'a>(
    label: &str,
    name: &str,
    selected: &str,
    options: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> String {
    let mut html = format!("<label>{label}<select name=\"{name}\">");
    for (value, label) in options {
        let flag = if value == selected { " selected" } else { "" };
        html.push_str(&format!(
            "<option value=\"{}\"{flag}>{}</option>",
            html_text(value),
            html_text(label)
        ));
    }
    html.push_str("</select></label>");
    html
}

fn feed_list(
    feeds: &[Feed],
    jobs: &[Job],
    params: &Params,
    period: &str,
    demo: bool,
) -> Result<String, DashboardError> {
    let mut html = String::from("<form class=\"filters\" action=\"/feeds\" method=\"get\">");
    let preset = if period.contains("..") {
        "custom"
    } else if period.len() == 7 {
        "month"
    } else {
        period
    };
    html.push_str(&select(
        "Period preset",
        "preset",
        preset,
        [
            ("30d", "Last 30 days"),
            ("ytd", "Year to date"),
            ("all", "Since inception"),
            ("custom", "Custom dates"),
            ("month", "Calendar month"),
        ],
    ));
    for (label, field, kind) in [
        ("From (UTC)", "from", "date"),
        ("To (UTC)", "to", "date"),
        ("Month (UTC)", "month", "month"),
    ] {
        write!(
            html,
            "<label>{label}<input type=\"{kind}\" name=\"{field}\" value=\"{}\"></label>",
            html_text(params.get(field))
        )?;
    }
    for (label, field, get_value) in [
        (
            "Venue",
            "venue",
            (|feed: &Feed| feed.feed.venue.as_str()) as fn(&Feed) -> &str,
        ),
        ("Instrument", "instrument", |feed: &Feed| {
            feed.feed.instrument.as_str()
        }),
        ("Interval", "interval", |feed: &Feed| {
            feed.feed.interval.as_str()
        }),
    ] {
        let values = feeds
            .iter()
            .map(get_value)
            .collect::<std::collections::BTreeSet<_>>();
        html.push_str(&select(
            label,
            field,
            params.get(field),
            [("", "All")]
                .into_iter()
                .chain(values.into_iter().map(|value| (value, value))),
        ));
    }
    let statuses = [
        ("", "All"),
        ("completed", "Completed"),
        ("syncing", "Syncing"),
        ("partial", "Partial"),
        ("not-synced", "Not synced"),
        ("failed", "Failed"),
        ("no-fetcher", "No fetcher"),
        ("retention-limited", "Retention-limited"),
        ("stale", "Stale"),
    ];
    let filter_status = params.get("status");
    if !statuses.iter().any(|(value, _)| *value == filter_status) {
        return Err(DashboardError::query("Unknown status filter"));
    }
    html.push_str(&select("Status", "status", filter_status, statuses));
    html.push_str("<button type=\"submit\">Apply</button><a href=\"/feeds\">Reset</a></form>");
    html.push_str("<div class=\"table-scroll feed-table\"><table><thead><tr><th>Period</th><th>Dataset</th><th>Source</th><th>Instrument</th><th>Coverage</th><th>Status</th><th>Live</th><th>Last data</th><th>Latency <small>(p50 / p95)</small></th><th>Action</th></tr></thead><tbody>");
    let mut shown = false;
    for feed in feeds {
        let job = jobs.iter().find(|job| {
            job.feed_id == feed.feed.id && (demo || job.period == period) && job.state.active()
        });
        if !valid_id(&feed.feed.id) {
            return Err(DashboardError::api("Feed response contains an invalid ID"));
        }
        let status_matches = match filter_status {
            "" => true,
            "stale" => feed.stale,
            "retention-limited" => feed.retention_limited,
            other => status(feed, job).0 == other,
        };
        if !status_matches
            || [
                ("venue", feed.feed.venue.as_str()),
                ("instrument", feed.feed.instrument.as_str()),
                ("interval", feed.feed.interval.as_str()),
            ]
            .iter()
            .any(|(key, value)| !params.get(key).is_empty() && params.get(key) != *value)
        {
            continue;
        }
        shown = true;
        let (coverage, badges, action) = feed_summary(feed, period, job);
        write!(
            html,
            "<tr><td>{}</td><th scope=\"row\">{}<div class=\"muted\">{}</div></th><td>{}<div class=\"muted\">{}</div></td><td>{}</td><td>{coverage}</td><td>{badges}</td><td>{}</td><td>{}</td><td>{}</td><td>{action}</td></tr>",
            html_text(&period_label(period)),
            html_text(&feed.feed.dataset),
            html_text(&feed.feed.interval),
            html_text(&feed.feed.source),
            html_text(&feed.feed.venue),
            html_text(&feed.feed.instrument),
            feed.freshness.live(),
            feed.freshness.last_data(),
            feed.freshness.latency()
        )?;
    }
    if !shown {
        html.push_str("<tr><td colspan=\"10\">No feeds match this period and filters.</td></tr>");
    }
    html.push_str("</tbody></table></div>");
    Ok(html)
}

fn feed_summary(feed: &Feed, period: &str, job: Option<&Job>) -> (String, String, String) {
    let coverage = match (feed.covered_count, feed.expected_count) {
        (_, Some(0)) => "No expected buckets".into(),
        (Some(done), Some(total)) => {
            let covered = percent(done, total);
            format!(
                "<progress aria-label=\"Archive coverage\" value=\"{covered}\" max=\"100\"></progress><span class=\"number\">{covered} %</span>"
            )
        }
        _ => "Coverage unavailable".into(),
    };
    let (class, label) = status(feed, job);
    let mut badges = format!("<span class=\"badge {class}\">{label}</span>");
    if let Some(error) = &feed.error {
        badges.push_str(&format!("<div class=\"muted\">{}</div>", html_text(error)));
    }
    if feed.retention_limited {
        badges.push_str("<span class=\"badge retention-limited\">retention-limited</span>");
    }
    if feed.stale {
        badges.push_str("<span class=\"badge stale\">STALE</span>");
    }
    let action = if feed
        .feed
        .fetcher
        .as_ref()
        .is_some_and(|name| !name.is_empty())
        && !matches!(feed.status, Status::NoFetcher)
    {
        format!(
            "<button type=\"button\" data-sync=\"{}\" data-period=\"{}\">Sync</button>",
            html_text(&feed.feed.id),
            html_text(period)
        )
    } else {
        let reason = html_text(feed.reason.as_deref().unwrap_or("No fetcher registered."));
        format!(
            "<div class=\"stack\"><div><button type=\"button\" disabled>Sync</button></div><small class=\"muted\">{reason}</small></div>"
        )
    };
    (coverage, badges, action)
}
