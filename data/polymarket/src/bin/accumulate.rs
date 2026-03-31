//! Incrementally accumulate Polymarket price history for all active markets.
//!
//! Designed to run daily via cron or systemd timer. On each run it:
//!   1. Fetches all active markets from the CLOB API.
//!   2. For each market, finds the latest candle already stored on disk.
//!   3. Fetches candles from (last_ts + 1 day) through yesterday.
//!   4. Appends new candles to the JSONL file, deduplicating by timestamp.
//!   5. Runs data quality checks and writes a daily quality report JSON.
//!      Exits with status 1 if any critical quality issues are found.
//!
//! Usage:
//!   accumulate [--output <dir>] [--fidelity <minutes>] [--lookback-days <n>]
//!
//! Options:
//!   --output <dir>          Storage directory (default: $GLITCH_DATA_DIR or ~/.local/share/glitch/polymarket)
//!   --fidelity <minutes>    Candle interval in minutes (default: 1440 for daily candles)
//!   --lookback-days <n>     Days to go back when no existing data is found (default: 30)

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::time::Instant;

use chrono::{DateTime, Datelike, Duration, TimeZone, Utc};
use tracing::{error, info, warn};

use glitch_data_polymarket::cron_metrics::{CronRunStats, emit as emit_metrics};
use glitch_data_polymarket::history::{Candle, HistoryClient};
use glitch_data_polymarket::quality::{self, IssueKind, MarketReport, QualityReport};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_target(false).init();

    let run_start = Instant::now();
    let args: Vec<String> = std::env::args().collect();
    let opts = parse_args(&args);

    fs::create_dir_all(&opts.output_dir)
        .unwrap_or_else(|e| panic!("failed to create output dir {}: {e}", opts.output_dir.display()));

    let client = HistoryClient::new();

    info!("fetching active markets");
    let markets = client
        .fetch_markets(None, None)
        .await
        .expect("failed to fetch markets");

    let active: Vec<_> = markets.into_iter().filter(|m| m.active && !m.closed).collect();
    info!(count = active.len(), "active markets found");

    // yesterday midnight UTC — we don't fetch today's incomplete candle
    let now = Utc::now();
    let end = Utc
        .with_ymd_and_hms(now.year(), now.month(), now.day(), 0, 0, 0)
        .unwrap();

    let mut total_appended: u64 = 0;
    let mut total_skipped: u64 = 0;

    for market in &active {
        let condition_id = &market.condition_id;
        let path = opts.output_dir.join(format!("{}_candles.jsonl", sanitize(condition_id)));

        // Determine what we already have
        let (existing_timestamps, last_ts) = read_existing_candles(&path);

        let start = match last_ts {
            Some(ts) => ts + Duration::minutes(opts.fidelity_minutes as i64),
            None => end - Duration::days(opts.lookback_days as i64),
        };

        if start >= end {
            info!(condition_id = %condition_id, "already up to date, skipping");
            continue;
        }

        info!(
            condition_id = %condition_id,
            start = %start.format("%Y-%m-%d"),
            end = %end.format("%Y-%m-%d"),
            "fetching candles"
        );

        let candles = match client
            .fetch_price_history(condition_id, start, end, opts.fidelity_minutes)
            .await
        {
            Ok(c) => c,
            Err(e) => {
                warn!(condition_id = %condition_id, error = %e, "failed to fetch, skipping");
                continue;
            }
        };

        let (appended, skipped) = append_candles(&path, &candles, &existing_timestamps);
        total_appended += appended;
        total_skipped += skipped;

        info!(
            condition_id = %condition_id,
            appended,
            skipped,
            "done"
        );
    }

    info!(
        markets = active.len(),
        total_appended,
        total_skipped,
        "accumulation complete"
    );

    // ── Data quality pass ────────────────────────────────────────────────────
    info!("running data quality checks");

    let mut market_reports: Vec<MarketReport> = Vec::new();

    for market in &active {
        let condition_id = &market.condition_id;
        let path = opts.output_dir.join(format!("{}_candles.jsonl", sanitize(condition_id)));
        let candles = read_all_candles(&path);
        let report = quality::check_market(condition_id, &candles, opts.fidelity_minutes, now);
        market_reports.push(report);
    }

    let date_str = end.format("%Y-%m-%d").to_string();
    let report = QualityReport::build(market_reports, &date_str);

    let report_path = opts
        .output_dir
        .join(format!("quality_report_{}.json", date_str));

    match serde_json::to_string_pretty(&report) {
        Ok(json) => {
            if let Err(e) = fs::write(&report_path, json) {
                error!(path = %report_path.display(), error = %e, "failed to write quality report");
            } else {
                info!(path = %report_path.display(), "quality report written");
            }
        }
        Err(e) => error!(error = %e, "failed to serialize quality report"),
    }

    info!(
        markets_checked = report.markets_checked,
        markets_ok = report.markets_ok,
        markets_with_issues = report.markets_with_issues,
        critical_issues = report.critical_issues_total,
        "quality check complete"
    );

    // ── Emit Prometheus metrics ──────────────────────────────────────────────
    let markets_with_gaps = report
        .markets
        .iter()
        .filter(|r| r.issues.iter().any(|i| matches!(i.kind, IssueKind::Gap)))
        .count();

    let stats = CronRunStats {
        run_timestamp: Utc::now().timestamp(),
        candles_fetched: total_appended,
        markets_with_gaps,
        run_duration_secs: run_start.elapsed().as_secs_f64(),
    };

    let pushgateway_url = std::env::var("PROMETHEUS_PUSHGATEWAY_URL").ok();
    if let Err(e) = emit_metrics(&stats, pushgateway_url.as_deref()).await {
        warn!(error = %e, "failed to push metrics to pushgateway (non-fatal)");
    }

    if report.has_critical() {
        error!(
            critical_issues = report.critical_issues_total,
            "CRITICAL data quality issues found — inspect quality report"
        );
        std::process::exit(1);
    }
}

/// Read existing candles from a JSONL file.
/// Returns (set of known timestamps, latest timestamp).
fn read_existing_candles(path: &PathBuf) -> (HashSet<i64>, Option<DateTime<Utc>>) {
    let mut timestamps = HashSet::new();
    let mut latest: Option<i64> = None;

    if !path.exists() {
        return (timestamps, None);
    }

    let file = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) => {
            warn!(path = %path.display(), error = %e, "could not open existing file");
            return (timestamps, None);
        }
    };

    for line in BufReader::new(file).lines() {
        let Ok(line) = line else { continue };
        let Ok(candle) = serde_json::from_str::<Candle>(&line) else { continue };
        timestamps.insert(candle.t);
        latest = Some(match latest {
            Some(prev) => prev.max(candle.t),
            None => candle.t,
        });
    }

    let latest_dt = latest.map(|ts| Utc.timestamp_opt(ts, 0).unwrap());
    (timestamps, latest_dt)
}

/// Read all candles from a JSONL file for quality checking.
fn read_all_candles(path: &PathBuf) -> Vec<Candle> {
    let mut candles = Vec::new();

    if !path.exists() {
        return candles;
    }

    let file = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) => {
            warn!(path = %path.display(), error = %e, "could not open file for quality check");
            return candles;
        }
    };

    for line in BufReader::new(file).lines() {
        let Ok(line) = line else { continue };
        let Ok(candle) = serde_json::from_str::<Candle>(&line) else { continue };
        candles.push(candle);
    }

    candles
}

/// Append candles not already present (by timestamp) to the JSONL file.
/// Returns (appended_count, skipped_count).
fn append_candles(path: &PathBuf, candles: &[Candle], existing: &HashSet<i64>) -> (u64, u64) {
    let mut appended = 0u64;
    let mut skipped = 0u64;

    let new_candles: Vec<&Candle> = candles
        .iter()
        .filter(|c| {
            if existing.contains(&c.t) {
                skipped += 1;
                false
            } else {
                true
            }
        })
        .collect();

    if new_candles.is_empty() {
        return (0, skipped);
    }

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap_or_else(|e| panic!("failed to open {} for append: {e}", path.display()));

    for candle in new_candles {
        let line = serde_json::to_string(candle).expect("serialization failed");
        writeln!(file, "{}", line).expect("write failed");
        appended += 1;
    }

    (appended, skipped)
}

/// Replace characters unsafe for filenames.
fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

struct Opts {
    output_dir: PathBuf,
    fidelity_minutes: u32,
    lookback_days: u32,
}

fn parse_args(args: &[String]) -> Opts {
    let default_dir = std::env::var("GLITCH_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            dirs_next::data_local_dir()
                .unwrap_or_else(|| PathBuf::from("/var/lib/glitch"))
                .join("glitch/polymarket")
        });

    let mut output_dir = default_dir;
    let mut fidelity_minutes: u32 = 1440; // daily candles
    let mut lookback_days: u32 = 30;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--output" => {
                i += 1;
                output_dir = PathBuf::from(&args[i]);
            }
            "--fidelity" => {
                i += 1;
                fidelity_minutes = args[i].parse().expect("--fidelity must be a positive integer");
            }
            "--lookback-days" => {
                i += 1;
                lookback_days = args[i].parse().expect("--lookback-days must be a positive integer");
            }
            "--help" | "-h" => {
                print_usage();
                std::process::exit(0);
            }
            other => {
                eprintln!("unknown argument: {other}");
                print_usage();
                std::process::exit(1);
            }
        }
        i += 1;
    }

    Opts { output_dir, fidelity_minutes, lookback_days }
}

fn print_usage() {
    eprintln!(
        "Usage: accumulate [--output <dir>] [--fidelity <minutes>] [--lookback-days <n>]\n\
         \n\
         Options:\n\
         --output <dir>         Data directory (default: $GLITCH_DATA_DIR or ~/.local/share/glitch/polymarket)\n\
         --fidelity <minutes>   Candle interval in minutes (default: 1440)\n\
         --lookback-days <n>    Initial lookback when no data exists (default: 30)"
    );
}
