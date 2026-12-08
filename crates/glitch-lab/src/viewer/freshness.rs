//! Present freshness evidence supplied by the feed service.

use serde::Deserialize;

use super::{feeds, html_text};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FollowState {
    Live,
    Lagging,
    Stalled,
    #[serde(rename = "not following", alias = "not_following")]
    NotFollowing,
    #[serde(rename = "n/a", alias = "not_applicable")]
    NotApplicable,
}

impl FollowState {
    fn badge(self) -> (&'static str, &'static str) {
        match self {
            Self::Live => ("safe", "live"),
            Self::Lagging => ("stale", "lagging"),
            Self::Stalled => ("failed", "stalled"),
            Self::NotFollowing => ("", "not following"),
            Self::NotApplicable => ("", "n/a"),
        }
    }
}

#[derive(Default, Deserialize)]
pub(super) struct Freshness {
    follow_state: Option<FollowState>,
    last_bucket_end: Option<String>,
    data_age_seconds: Option<u64>,
    ingest_latency_p50_ms: Option<u64>,
    ingest_latency_p95_ms: Option<u64>,
    #[serde(default)]
    clock_skew: bool,
}

impl Freshness {
    pub(super) fn live(&self) -> String {
        let (class, label) = if self.clock_skew {
            ("stale", "clock skew")
        } else {
            self.follow_state
                .map_or(("", "unknown"), FollowState::badge)
        };
        format!("<span class=\"badge {class}\">{label}</span>")
    }

    pub(super) fn last_data(&self) -> String {
        let Some(close) = &self.last_bucket_end else {
            return "—".into();
        };
        let close = html_text(close.strip_suffix('Z').unwrap_or(close)).replace('T', " ");
        let details = if self.clock_skew {
            "Timestamp ahead of backend clock".into()
        } else {
            self.data_age_seconds
                .map_or_else(|| "Age unknown".into(), relative_age)
        };
        format!("<span class=\"number\">{close} UTC</span><div class=\"muted\">{details}</div>")
    }

    pub(super) fn latency(&self) -> String {
        if self.clock_skew {
            return "—".into();
        }
        let p50 = milliseconds(self.ingest_latency_p50_ms);
        let p95 = milliseconds(self.ingest_latency_p95_ms);
        format!("<span class=\"number\">{p50} / {p95}</span>")
    }
}

fn milliseconds(value: Option<u64>) -> String {
    value.map_or_else(|| "—".into(), |ms| format!("{ms} ms"))
}

fn relative_age(seconds: u64) -> String {
    match seconds {
        0..=59 => format!("{seconds} s ago"),
        60..=3_599 => format!("{} min ago", seconds / 60),
        3_600..=86_399 => format!("{} h {} min ago", seconds / 3_600, seconds % 3_600 / 60),
        _ => format!("{} d {} h ago", seconds / 86_400, seconds % 86_400 / 3_600),
    }
}

#[derive(Deserialize)]
struct Health {
    feed_id: String,
    follow_state: FollowState,
    data_age_seconds: Option<u64>,
}

pub(super) fn health_banner(reader: &dyn feeds::FeedReader) -> String {
    let health: Vec<Health> = match feeds::read(reader, "/api/health") {
        Ok(records) => records,
        Err(error) => {
            return format!(
                "<p class=\"error\" role=\"alert\">Health unavailable. {}</p>",
                html_text(&error.message)
            );
        }
    };
    let mut list = String::new();
    for row in health
        .iter()
        .filter(|row| matches!(row.follow_state, FollowState::Stalled))
    {
        let id = html_text(&row.feed_id);
        let age = row
            .data_age_seconds
            .map_or_else(|| "age unknown".into(), relative_age);
        list.push_str(&format!("<li>{id} · {age}</li>"));
    }
    if list.is_empty() {
        String::new()
    } else {
        format!(
            "<div class=\"error health\" role=\"status\"><strong class=\"badge failed\">Stalled feeds</strong><ul>{list}</ul></div>"
        )
    }
}
