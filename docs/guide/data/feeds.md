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

## Import a Bitget v3 public session

Use the offline importer to replay a short, single-instrument capture of the
Bitget UTA v3 JSON `books` and `publicTrade` topics. Each input line contains the
capture's UTC receipt time in Unix milliseconds and the original JSON payload
as `frame`. Encode a plain WebSocket `pong` as a JSON string. Preserve capture
order and start a new import for each session.

```sh
glitch-feeds recordings-import-bitget config/live-sources.toml ARCHIVE_ROOT BTCUSDT < frames.ndjson
```

The archive instrument is `BTCUSDT`, `ETHUSDT` or `SOLUSDT` for spot. Add
`-PERP` for the corresponding USDT perpetual. Replay with the existing
`/api/markets/recordings/bitget/BTCUSDT` endpoint (substitute the instrument as needed).
The normal retention window, payload cap and configured replay depth apply.

The first update must bridge the snapshot sequence. Each later update must
link to the preceding update. The importer keeps up to 1,000 levels on each
side in memory before cutting each archived book to the configured depth.
Input is capped at 4 MiB, each input line at 256 KiB and each normalized
archive batch at 256 KiB. An import records its session boundaries as gaps.
On a corrupt or unsupported frame it commits the validated prefix and a gap,
then exits with an error. Start again from a fresh snapshot after a gap.

Zero-size updates are unverified in the v3 JSON depth specification used
here. The importer rejects them and writes a gap. It also rejects crossed
or one-sided books, legacy trade snapshots and sequence resets. Bitget
removed the v3 checksum field in May 2026. Sequence continuity is the
documented integrity check.

This command reads local input only. Bitget's real mode has no collector
and remains disabled by default.

[Bitget v3 depth](https://www.bitget.com/docs/uta/websocket/public/Order-Book-Channel) ·
[Bitget v3 trades](https://www.bitget.com/docs/uta/websocket/public/New-Trades-Channel) ·
[Bitget v3 changelog](https://www.bitget.com/legacy-docs/uta/changelog)
