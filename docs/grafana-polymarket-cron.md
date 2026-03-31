# Grafana: Polymarket Daily Accumulate Cron

Dashboard for monitoring the daily Polymarket candle accumulation job.

## Architecture

```
accumulate (cron/systemd) ──push──▶ Pushgateway ──scrape──▶ Prometheus ──▶ Grafana
```

The `accumulate` binary is a one-shot process. Because pull-based Prometheus scraping
doesn't work for short-lived jobs, metrics are pushed to a Pushgateway at the end of
each run. Prometheus then scrapes the gateway on its normal interval.

## Setup

### 1. Run a Pushgateway

```bash
docker run -d -p 9091:9091 prom/pushgateway
```

### 2. Configure Prometheus

Add a scrape job in `prometheus.yml`:

```yaml
scrape_configs:
  - job_name: pushgateway
    honor_labels: true
    static_configs:
      - targets: ["localhost:9091"]
```

### 3. Set environment variable

```bash
export PROMETHEUS_PUSHGATEWAY_URL=http://localhost:9091
```

The `accumulate` binary reads this variable at runtime. If unset, metrics are still
rendered internally (visible in debug logs) but not pushed.

### 4. Run the accumulate binary

```bash
cargo run --bin accumulate
# or via systemd timer — see infra/accumulate.service
```

## Metrics Reference

| Metric | Type | Description |
|---|---|---|
| `polymarket_cron_last_run_timestamp` | gauge | Unix timestamp (UTC) of the last completed run |
| `polymarket_cron_candles_fetched_total` | gauge | Candles written to storage in this run |
| `polymarket_cron_markets_with_gaps_total` | gauge | Markets with at least one gap issue |
| `polymarket_cron_run_duration_seconds` | gauge | Wall-clock duration of the run in seconds |

All metrics are pushed under job label `polymarket_accumulate`.

## Grafana Dashboard Panels

### Panel 1 — Last Run Timestamp

- **Type:** Stat
- **Query:** `polymarket_cron_last_run_timestamp{job="polymarket_accumulate"}`
- **Unit:** Time (Unix timestamp → datetime)
- **Thresholds:** Green if within last 26 hours, red otherwise

### Panel 2 — Candles Fetched

- **Type:** Stat
- **Query:** `polymarket_cron_candles_fetched_total{job="polymarket_accumulate"}`
- **Unit:** short
- **Description:** Total new candles written in the most recent run. Zero on an up-to-date day is normal.

### Panel 3 — Markets With Gaps

- **Type:** Stat
- **Query:** `polymarket_cron_markets_with_gaps_total{job="polymarket_accumulate"}`
- **Unit:** short
- **Thresholds:** Green = 0, Yellow > 0, Red > 5
- **Alert:** Fire when value > 5 to catch systematic data quality regression.

### Panel 4 — Run Duration

- **Type:** Time Series (or Stat)
- **Query:** `polymarket_cron_run_duration_seconds{job="polymarket_accumulate"}`
- **Unit:** Seconds
- **Description:** Track over time to catch slowdowns. Expected range: 30–300 seconds.

### Panel 5 — Run Freshness Alert

- **Type:** Alert rule
- **Expression:** `time() - polymarket_cron_last_run_timestamp{job="polymarket_accumulate"} > 90000`
- **Description:** Fires if the last run was more than 25 hours ago, indicating the cron job failed or was skipped.

## Alerting

Recommended Grafana alert rules:

```yaml
- alert: PolymarketCronMissed
  expr: time() - polymarket_cron_last_run_timestamp{job="polymarket_accumulate"} > 90000
  for: 5m
  labels:
    severity: critical
  annotations:
    summary: Polymarket accumulate cron has not run in over 25 hours

- alert: PolymarketDataGaps
  expr: polymarket_cron_markets_with_gaps_total{job="polymarket_accumulate"} > 5
  for: 0m
  labels:
    severity: warning
  annotations:
    summary: "{{ $value }} Polymarket markets have candle gaps"
```
