---
title: Troubleshooting
description: Diagnose common mock dashboard and backtest failures and find the next check.
order: 4
---

# Troubleshooting

Open **Run log** on a failed trial before retrying. Keep the failed trial in the
record. The checks below point to the repository's mock tests and deployment
configuration.

| Symptom | Cause and fix | Verification |
| --- | --- | --- |
| **No hourly archives with coverage** | The filter excludes the feed, or the archive lacks a published range with at least two consecutive hours. Clear the asset-class filter and wait for an hourly archive sync to publish coverage. | The [archive catalog implementation](../../crates/glitch-feeds/src/backtests/archives.rs) omits feeds with empty coverage. |
| **Unknown hourly candle archive** | The selected feed is unavailable for hourly replay. Reload **Backtests** and choose a feed from **Hourly candle feed**. | The [backtest lifecycle test](../../crates/glitch-feeds/src/backtests.rs) submits a five-minute feed and receives 404. |
| **Hourly archive has a coverage gap** | The requested dates cross a missing hour. Use a single interval from **Available UTC ranges**, keeping its end exclusive. | The [archive test](../../crates/glitch-feeds/src/backtests/archives.rs) requests two hours across 2026-03-04 00:00 UTC and receives a gap error. |
| **Invalid UTC range** | The service accepts 2–512 whole UTC hours ending in the past or at the current hour boundary. Reset to the prefilled range for the selected archive. | The [backtest lifecycle test](../../crates/glitch-feeds/src/backtests.rs) submits an end one millisecond past a whole hour and receives 400. |
| **Sandbox supervisor unavailable** | The standalone dashboard lacks the supervisor configured by the container entrypoint. Start feeds and the runner together with the [Compose deployment](../container-deploy.md). | The [backtest lifecycle test](../../crates/glitch-feeds/src/backtests.rs) runs with no supervisor configured and records failure. |
| **No container connected** | The runner could not connect to feeds in time. Restore **strategy-runner** within the same Compose project and retry after it starts. | The [container smoke test](../../deploy/check-feeds-container.sh) stops the runner, checks the failed trial, restarts it, and completes a fresh trial. |
| **Proxy returns 403 on all routes** | The upstream token or Host is missing or incorrect. Check [proxy setup](../container-deploy.md#deploy-through-a-private-https-proxy) on both sides. | The [container smoke test](../../deploy/check-feeds-container.sh) sends requests without a token and with an unexpected Host. |
| **Reads work but creating a strategy returns 403** | A write requires a matching Origin. Open the dashboard using its configured HTTPS host and have the proxy preserve the browser's Origin. | The [container smoke test](../../deploy/check-feeds-container.sh) submits a draft with a different Origin and receives 403. |
| **Host port does not answer** | Base Compose publishes zero host ports. Open the configured [private HTTPS proxy](../container-deploy.md) hostname. | Inspect [base Compose](../../compose.yaml) for the feeds listener and absence of a published port. |
| **Feeds stays unhealthy** | The internal health request must reach the listener with the configured Host and a readable token file. Inspect feeds status and startup logs in the same Compose project. Correct the file mount, its permissions, or the feeds host, then recreate feeds and wait for a healthy status. | The [health check](../../compose.yaml) reads the mounted file and requires a successful internal HTTP response. |
