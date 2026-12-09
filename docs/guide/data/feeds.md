---
title: "Feeds"
description: "Follow public observations through the Markets cache and historical sync jobs."
order: 20
---

# Feeds

| Path | Flow | Storage |
| --- | --- | --- |
| Markets, real mode | An explicit Coinbase taker fee enables public BTC-USD polling. Markets reads the cache. | Memory. Book history keeps one snapshot per receipt minute for up to 24 hours. Restart clears it. |
| Markets, mock mode | The service builds synthetic books, trades, candles and pool quotes from fixtures. | Generated in memory. Look for **MOCK DATA**. |
| Archive | **Sync** queues a supported backfill for the selected month. The worker validates the fetched inputs. | Local archive files and SQLite job evidence. Keep them together. |
| Offline Coinbase WebSocket replay | Import an operator-supplied single-product capture. A fresh snapshot is required after a gap. | Bounded local recording archive. |
| Standalone collectors | An operator starts a bounded public capture or one-shot quote sample. | Each collector defines its own output. These runs do not populate Markets. |

In **Add feed**, **Keep fresh in mock mode** is available for Hyperliquid
candles. The scheduler targets the latest eligible closed bucket after a
five-second offset. It skips earlier slots after downtime. Use **Stop
following** to pause scheduling. Use Archive coverage to inspect missed
buckets. Archive syncs for Coinbase and Binance are manual.

| Follow state | Meaning |
| --- | --- |
| `n/a` / `not following` | Static archive / fetcher without a schedule. |
| `live` | Recent scheduled success and data within the lag threshold. |
| `lagging` | Recent scheduled success but the newest close exceeds the lag threshold. |
| `stalled` | No usable scheduled success yet, or the last one exceeds the stall threshold. |

The default lag and stall thresholds are two and five feed intervals.
Manual and failed jobs cannot refresh scheduled success.

**Data age** is elapsed time since the newest observed close.
**Ingest latency** measures retrieval time minus close time. The p50 and p95
use the earliest recorded retrieval per close for up to 100 recent closes.
Backfill retrieval can be much later than publication. **Source RTT** is
request round-trip time from the latest usable fetch. Check for clock skew
when retrieval or close times disagree with the collector clock.

[Feed service reference](../../data-feeds.md#freshness-and-latency)

To inspect captured Coinbase books and trades, use the
[offline import command](../../data-feeds/coinbase.md#offline-exchange-websocket-replay).
The same archive is available at `/api/markets/recordings/coinbase/BTC-USD`
through the feed service. Each event identifies its time basis. Gap events
mark where consumers should reset their state. The offline importer works
with the default disabled live-source configuration.

## Live sources

Open **Data → Live sources** to inspect the WebSocket source configuration
loaded by the service. The page lists venue state, configured instruments and
the age and payload limits per instrument. **Off** means collection is disabled.
**Blocked** includes the server's reason, such as an unavailable collector.
The page refreshes its status from the service every five seconds after each
request finishes.

The page is read-only and links to the required Binance terms. Acceptance for
managed archive feeds does not grant permission to start WebSocket collection.
The **MOCK DATA** badge identifies the offline service mode. Offline replay can
contain recorded events even while the corresponding collector is off.
