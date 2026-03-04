use chrono::{DateTime, TimeZone, Utc};

/// Current UTC timestamp in milliseconds.
pub fn timestamp_ms() -> i64 {
    Utc::now().timestamp_millis()
}

/// Parse a millisecond timestamp into a `DateTime<Utc>`.
pub fn from_timestamp_ms(ms: i64) -> Option<DateTime<Utc>> {
    Utc.timestamp_millis_opt(ms).single()
}

/// Format a `DateTime<Utc>` as ISO 8601 string.
pub fn format_iso(dt: &DateTime<Utc>) -> String {
    dt.to_rfc3339()
}
