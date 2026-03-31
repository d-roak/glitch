//! Prometheus metrics recording and push for the daily accumulate cron job.
//!
//! Since the accumulate binary is a one-shot process (not a long-running service),
//! metrics are recorded into a local Prometheus recorder and pushed to a Pushgateway
//! at the end of each run. Grafana then reads these via Prometheus scraping the gateway.
//!
//! Emitted metrics:
//!   polymarket_cron_last_run_timestamp     - Unix timestamp (UTC) of the last completed run
//!   polymarket_cron_candles_fetched_total  - Candles written to storage in this run
//!   polymarket_cron_markets_with_gaps_total - Markets with at least one gap issue
//!   polymarket_cron_run_duration_seconds   - Wall-clock duration of the run

use metrics::gauge;
use metrics_exporter_prometheus::{PrometheusBuilder, PrometheusHandle};

/// Stats collected from a single accumulate cron run.
pub struct CronRunStats {
    /// Unix timestamp (UTC) when the run completed.
    pub run_timestamp: i64,
    /// Total candles appended across all markets.
    pub candles_fetched: u64,
    /// Markets with at least one gap issue in the quality report.
    pub markets_with_gaps: usize,
    /// Wall-clock duration of the full run in seconds.
    pub run_duration_secs: f64,
}

/// Record cron run stats into the currently active metrics recorder.
pub fn record_cron_run(stats: &CronRunStats) {
    gauge!("polymarket_cron_last_run_timestamp").set(stats.run_timestamp as f64);
    gauge!("polymarket_cron_candles_fetched_total").set(stats.candles_fetched as f64);
    gauge!("polymarket_cron_markets_with_gaps_total").set(stats.markets_with_gaps as f64);
    gauge!("polymarket_cron_run_duration_seconds").set(stats.run_duration_secs);
}

/// Build a local Prometheus recorder, record run stats, render the exposition text,
/// and push it to a Pushgateway if a URL is provided.
///
/// This does **not** install a global recorder — metrics are captured in a scoped
/// recorder so the binary can call this safely without prior setup.
///
/// Set `PROMETHEUS_PUSHGATEWAY_URL` to enable push; omit it to skip push (metrics
/// are still rendered to a string and logged at debug level).
pub async fn emit(stats: &CronRunStats, pushgateway_url: Option<&str>) -> Result<(), reqwest::Error> {
    let recorder = PrometheusBuilder::new().build_recorder();
    let handle: PrometheusHandle = recorder.handle();

    metrics::with_local_recorder(&recorder, || {
        record_cron_run(stats);
    });

    let body = handle.render();
    tracing::debug!(metrics = %body, "cron metrics rendered");

    if let Some(url) = pushgateway_url {
        push_to_gateway(&body, url).await?;
    }

    Ok(())
}

/// POST rendered Prometheus text to a Pushgateway.
///
/// Uses a PUT request to `{url}/metrics/job/polymarket_accumulate` which replaces
/// the entire metric group on each push (idiomatic for batch jobs).
async fn push_to_gateway(body: &str, url: &str) -> Result<(), reqwest::Error> {
    let push_url = format!(
        "{}/metrics/job/polymarket_accumulate",
        url.trim_end_matches('/')
    );

    let response = reqwest::Client::new()
        .put(&push_url)
        .header("Content-Type", "text/plain; version=0.0.4")
        .body(body.to_owned())
        .send()
        .await?;

    if response.status().is_success() {
        tracing::info!(url = %push_url, "metrics pushed to pushgateway");
    } else {
        tracing::warn!(
            status = %response.status(),
            url = %push_url,
            "pushgateway returned non-success status"
        );
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use metrics_exporter_prometheus::PrometheusBuilder;

    fn make_stats() -> CronRunStats {
        CronRunStats {
            run_timestamp: 1_700_000_000,
            candles_fetched: 42,
            markets_with_gaps: 3,
            run_duration_secs: 12.5,
        }
    }

    #[test]
    fn record_cron_run_emits_all_four_metrics() {
        let recorder = PrometheusBuilder::new().build_recorder();
        let handle = recorder.handle();

        metrics::with_local_recorder(&recorder, || {
            record_cron_run(&make_stats());
        });

        let rendered = handle.render();
        assert!(rendered.contains("polymarket_cron_last_run_timestamp"), "missing last_run_timestamp");
        assert!(rendered.contains("polymarket_cron_candles_fetched_total"), "missing candles_fetched_total");
        assert!(rendered.contains("polymarket_cron_markets_with_gaps_total"), "missing markets_with_gaps_total");
        assert!(rendered.contains("polymarket_cron_run_duration_seconds"), "missing run_duration_seconds");
    }

    #[test]
    fn record_cron_run_values_are_correct() {
        let recorder = PrometheusBuilder::new().build_recorder();
        let handle = recorder.handle();

        metrics::with_local_recorder(&recorder, || {
            record_cron_run(&make_stats());
        });

        let rendered = handle.render();
        // candles_fetched = 42
        assert!(rendered.contains("42"), "candles_fetched value missing");
        // run_duration = 12.5
        assert!(rendered.contains("12.5"), "run_duration value missing");
        // markets_with_gaps = 3
        assert!(rendered.contains("3"), "markets_with_gaps value missing");
    }
}
