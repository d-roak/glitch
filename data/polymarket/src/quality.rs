//! Data quality validation for Polymarket candle data.
//!
//! Checks run after each accumulation pass:
//!   - Gap detection: missing candles between first and last timestamp
//!   - Staleness: last candle older than 25 hours
//!   - Price anomalies: values outside [0.0, 1.0] for binary markets

use std::collections::HashSet;

use chrono::{DateTime, Duration, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use tracing::{error, warn};

use crate::history::Candle;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Warning,
    Critical,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueKind {
    Gap,
    Stale,
    Anomaly,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QualityIssue {
    pub kind: IssueKind,
    pub severity: Severity,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketReport {
    pub condition_id: String,
    pub candle_count: usize,
    pub issues: Vec<QualityIssue>,
}

impl MarketReport {
    pub fn is_ok(&self) -> bool {
        self.issues.is_empty()
    }

    pub fn has_critical(&self) -> bool {
        self.issues.iter().any(|i| i.severity == Severity::Critical)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QualityReport {
    pub date: String,
    pub generated_at: DateTime<Utc>,
    pub markets_checked: usize,
    pub markets_ok: usize,
    pub markets_with_issues: usize,
    pub critical_issues_total: usize,
    pub markets: Vec<MarketReport>,
}

impl QualityReport {
    pub fn has_critical(&self) -> bool {
        self.critical_issues_total > 0
    }

    pub fn build(markets: Vec<MarketReport>, date: &str) -> Self {
        let markets_checked = markets.len();
        let markets_ok = markets.iter().filter(|r| r.is_ok()).count();
        let markets_with_issues = markets_checked - markets_ok;
        let critical_issues_total = markets
            .iter()
            .flat_map(|r| &r.issues)
            .filter(|i| i.severity == Severity::Critical)
            .count();

        Self {
            date: date.to_string(),
            generated_at: Utc::now(),
            markets_checked,
            markets_ok,
            markets_with_issues,
            critical_issues_total,
            markets,
        }
    }
}

/// Check for missing candles (gaps) within the stored time range.
///
/// Given `fidelity_minutes`, we expect one candle every `fidelity_minutes * 60` seconds
/// between the earliest and latest candle timestamps. Any missing step is a gap.
pub fn check_gaps(condition_id: &str, candles: &[Candle], fidelity_minutes: u32) -> Vec<QualityIssue> {
    if candles.len() < 2 {
        return Vec::new();
    }

    let step_secs = fidelity_minutes as i64 * 60;
    let known: HashSet<i64> = candles.iter().map(|c| c.t).collect();
    let min_ts = candles.iter().map(|c| c.t).min().unwrap();
    let max_ts = candles.iter().map(|c| c.t).max().unwrap();

    let mut gaps = 0usize;
    let mut t = min_ts + step_secs;
    while t <= max_ts {
        if !known.contains(&t) {
            gaps += 1;
        }
        t += step_secs;
    }

    if gaps == 0 {
        return Vec::new();
    }

    let severity = if gaps > 3 { Severity::Critical } else { Severity::Warning };
    let detail = format!("{} missing candle(s) (fidelity: {}min)", gaps, fidelity_minutes);

    match severity {
        Severity::Critical => error!(condition_id, gaps, "CRITICAL: gap in candle data"),
        Severity::Warning => warn!(condition_id, gaps, "gap in candle data"),
    }

    vec![QualityIssue { kind: IssueKind::Gap, severity, detail }]
}

/// Check whether the most recent candle is older than 25 hours.
///
/// An empty candle slice is treated as a critical issue (entire market missing).
pub fn check_stale(condition_id: &str, candles: &[Candle], now: DateTime<Utc>) -> Vec<QualityIssue> {
    let last_ts = match candles.iter().map(|c| c.t).max() {
        Some(ts) => ts,
        None => {
            error!(condition_id, "CRITICAL: no candles found — entire market data missing");
            return vec![QualityIssue {
                kind: IssueKind::Stale,
                severity: Severity::Critical,
                detail: "no candles found — entire market data missing".to_string(),
            }];
        }
    };

    let last_dt = Utc.timestamp_opt(last_ts, 0).unwrap_or_else(|| Utc.timestamp_opt(0, 0).unwrap());
    let age = now - last_dt;

    if age > Duration::hours(25) {
        let hours = age.num_hours();
        warn!(condition_id, hours, "stale data: last candle older than 25h");
        return vec![QualityIssue {
            kind: IssueKind::Stale,
            severity: Severity::Warning,
            detail: format!("last candle is {}h old (threshold: 25h)", hours),
        }];
    }

    Vec::new()
}

/// Check for price anomalies in binary markets (price must be in [0.0, 1.0]).
pub fn check_anomalies(condition_id: &str, candles: &[Candle]) -> Vec<QualityIssue> {
    let anomalies: usize = candles
        .iter()
        .filter(|c| c.p < 0.0 || c.p > 1.0 || c.p.is_nan() || c.p.is_infinite())
        .count();

    if anomalies == 0 {
        return Vec::new();
    }

    let severity = if anomalies > candles.len() / 10 { Severity::Critical } else { Severity::Warning };
    let detail = format!("{} candle(s) with price outside [0.0, 1.0]", anomalies);
    warn!(condition_id, anomalies, "price anomalies detected");

    vec![QualityIssue { kind: IssueKind::Anomaly, severity, detail }]
}

/// Run all quality checks for a market and return its report.
pub fn check_market(
    condition_id: &str,
    candles: &[Candle],
    fidelity_minutes: u32,
    now: DateTime<Utc>,
) -> MarketReport {
    let mut issues = Vec::new();
    issues.extend(check_gaps(condition_id, candles, fidelity_minutes));
    issues.extend(check_stale(condition_id, candles, now));
    issues.extend(check_anomalies(condition_id, candles));

    MarketReport {
        condition_id: condition_id.to_string(),
        candle_count: candles.len(),
        issues,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, Utc};

    fn candle(t: i64, p: f64) -> Candle {
        Candle { t, p }
    }

    // ── gap detection ────────────────────────────────────────────────────────

    #[test]
    fn gap_detection_no_gaps() {
        // Daily candles at 86400s intervals: 0, 86400, 172800
        let candles = vec![candle(0, 0.5), candle(86400, 0.6), candle(172800, 0.7)];
        let issues = check_gaps("cid", &candles, 1440);
        assert!(issues.is_empty());
    }

    #[test]
    fn gap_detection_warning_one_gap() {
        // Missing candle at 86400
        let candles = vec![candle(0, 0.5), candle(172800, 0.7)];
        let issues = check_gaps("cid", &candles, 1440);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].kind, IssueKind::Gap);
        assert_eq!(issues[0].severity, Severity::Warning);
    }

    #[test]
    fn gap_detection_critical_many_gaps() {
        // Only first and last candle present over a 10-day range (8 gaps)
        let candles = vec![candle(0, 0.5), candle(864000, 0.6)];
        let issues = check_gaps("cid", &candles, 1440);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].severity, Severity::Critical);
    }

    #[test]
    fn gap_detection_single_candle_no_issue() {
        let candles = vec![candle(0, 0.5)];
        let issues = check_gaps("cid", &candles, 1440);
        assert!(issues.is_empty());
    }

    // ── staleness ────────────────────────────────────────────────────────────

    #[test]
    fn stale_check_fresh_data() {
        let now = Utc::now();
        let last_ts = (now - Duration::hours(1)).timestamp();
        let candles = vec![candle(last_ts, 0.5)];
        let issues = check_stale("cid", &candles, now);
        assert!(issues.is_empty());
    }

    #[test]
    fn stale_check_stale_data() {
        let now = Utc::now();
        let last_ts = (now - Duration::hours(30)).timestamp();
        let candles = vec![candle(last_ts, 0.5)];
        let issues = check_stale("cid", &candles, now);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].kind, IssueKind::Stale);
        assert_eq!(issues[0].severity, Severity::Warning);
    }

    #[test]
    fn stale_check_empty_candles_is_critical() {
        let issues = check_stale("cid", &[], Utc::now());
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].severity, Severity::Critical);
    }

    // ── price anomalies ──────────────────────────────────────────────────────

    #[test]
    fn anomaly_check_valid_prices() {
        let candles = vec![candle(0, 0.0), candle(1, 0.5), candle(2, 1.0)];
        let issues = check_anomalies("cid", &candles);
        assert!(issues.is_empty());
    }

    #[test]
    fn anomaly_check_negative_price() {
        let candles = vec![candle(0, -0.1), candle(1, 0.5)];
        let issues = check_anomalies("cid", &candles);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].kind, IssueKind::Anomaly);
    }

    #[test]
    fn anomaly_check_price_above_one() {
        let candles = vec![candle(0, 1.01), candle(1, 0.5)];
        let issues = check_anomalies("cid", &candles);
        assert_eq!(issues.len(), 1);
    }

    #[test]
    fn anomaly_check_nan_price() {
        let candles = vec![candle(0, f64::NAN), candle(1, 0.5)];
        let issues = check_anomalies("cid", &candles);
        assert_eq!(issues.len(), 1);
    }

    #[test]
    fn anomaly_check_many_bad_prices_is_critical() {
        // >10% anomalous → Critical
        let mut candles: Vec<Candle> = (0..9).map(|i| candle(i, 0.5)).collect();
        candles.push(candle(9, 1.5)); // 10% anomalous → exactly at boundary
        candles.push(candle(10, 1.5)); // 2/11 > 10% → Critical
        let issues = check_anomalies("cid", &candles);
        assert_eq!(issues[0].severity, Severity::Critical);
    }
}
