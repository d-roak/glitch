---
title: "Feeds"
description: "Follow public observations through the Markets cache and historical sync jobs."
order: 20
---

# Feeds

| Path | Flow | Storage |
| --- | --- | --- |
| Markets, real mode | Venues streamed with `--live-sources` appear as recorded pairs. An explicit Coinbase taker fee separately enables public BTC-USD polling, which reads its own cache. | Recorded pairs read the rolling replay archive. Polling keeps one book snapshot per receipt minute in memory for up to 24 hours. Restart clears it. |
| Markets, mock mode | The service builds synthetic books, trades, candles and pool quotes from fixtures. | Generated in memory. Look for **MOCK DATA**. |
| Archive | **Backfill** queues a supported backfill for the selected period. The worker validates the fetched inputs. | Local archive files and SQLite job evidence. Keep them together. |
| Offline Coinbase WebSocket replay | Import an operator-supplied single-product capture. A fresh snapshot is required after a gap. | Bounded local recording archive. |
| Standalone collectors | An operator starts a bounded public capture or one-shot quote sample. | Each collector defines its own output. These runs do not populate Markets. |

After submitting a **Backfill**, use **View job #…** in the receipt to open
that job's progress, status and error. The link still opens the same job
after it moves from Active to Recent. If Feeds, Archive or Jobs cannot load,
the dashboard shows the error and retries the read after three seconds.
Backfill and cancel requests are sent only when you use their controls.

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

In the feed detail chart, dashed data age rises between recorded retrievals
and drops when the collector observes a newer bucket. Dots show measured
ingest latency at those retrievals. The axes abbreviate large values. Hover
or focus the plot to read measurements in milliseconds and seconds.

[Feed service reference](../../data-feeds.md#freshness-and-latency)

To inspect captured Coinbase books and trades, use the
[offline import command](../../data-feeds/coinbase.md#offline-exchange-websocket-replay).
The same archive is available at `/api/markets/recordings/coinbase/BTC-USD`
through the feed service. Each event identifies its time basis. Gap events
mark where consumers should reset their state. The offline importer works
with the default disabled live-source configuration.

## Edit a mock REST source

Open a registered REST feed from **Feeds** to edit its HTTPS endpoint, auth
reference, or response mapping. **Save source** validates the request
template, pagination and JSON pointers before applying the changes together.
After a sync is queued, create a new feed ID to change the source.

## Test a public REST endpoint

The dashboard's **Test endpoint** button runs the connector against offline
fixtures in mock mode. To make a one-time request to an unauthenticated public
REST candle endpoint, run the Feeds CLI with explicit public access:

```sh
glitch-feeds test-rest-endpoint --public < feed.json
```

Use the REST feed definition accepted by **Add feed**, including its explicit
`rest_settings` mapping. For example:

```json
{
  "id": "user-eth-hourly",
  "connector": "rest_candles",
  "instrument": "ETH/USD",
  "interval_minutes": 60,
  "start": "2025-01-01",
  "endpoint": "https://provider.example.net",
  "rest_settings": {
    "path_template": "/candles/{symbol}?interval={interval}&from={start_ms}&to={end_ms}",
    "rows": "", "time": "/0", "open": "/1", "high": "/2", "low": "/3",
    "close": "/4", "volume": "/5", "pagination": "none"
  }
}
```

Supply a public HTTPS DNS name on port 443. The command reads at most 16 KiB
of configuration and makes one GET for the first UTC candle window, starting
at offset zero for an offset-paginated mapping. The shared feed transport uses
public IPv4 DNS answers directly, disables proxies, redirects and retries,
and limits connection time to 3 seconds, HTTP time to 8 seconds, and the
response to 512 KiB. Pacing writes the local cache file
`~/.cache/glitch/publisher-feed-rate-limit.json`. An HTTP 429 stops the command
and applies a shared cooldown. An HTTP 451 stops the command with a geographic
restriction error.

The output contains one normalized candle under `rows` and `"mock": false`.
An empty, extra or invalid candle fails the dry run. The command does not
register a feed or write evidence. Use the separate operator auth mode below for an endpoint that requires a
bearer token.

## Collect a public REST candle window

```sh
glitch-feeds collect-rest-window --public 72 < feed.json
```

This operator command uses the same feed definition and transport, starting
at the configured UTC date. Request 1 to 750 consecutive candles. Offset
pagination uses pages of up to 50 and a budget of 16 GETs, including any
empty terminal page. A failed request, including HTTP 429 or 451, stops
collection.
The command writes normalized JSON to stdout only after validating the full
window. Missing, duplicate, out-of-order, or extra candles fail collection.

Like `test-rest-endpoint`, this explicit operator command bypasses the
registry's `mock_only` flag. Public collection rejects auth references and
never writes to the feed registry or archive. Both commands use the same local
pacing cache. Dashboard public testing and managed collection remain disabled.

## Import a Bitget v3 public session

Use the offline importer to replay a short, single-instrument capture of the
Bitget UTA v3 JSON `books` and `publicTrade` topics. Each input line contains the
capture's UTC receipt time in Unix milliseconds and the original JSON payload
as `frame`. Use an existing local archive directory. Encode a plain WebSocket `pong` as a JSON string. Preserve capture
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

The live v3 feed deletes a level with size `"0"`, which the published
specification omits; the importer removes that level. Futures trade frames can
list fills out of time order, so the importer orders each frame's fills by
venue time and keeps wire order for ties. It rejects negative sizes, crossed
or one-sided books, legacy trade snapshots and sequence resets. Bitget
removed the v3 checksum field in May 2026. Sequence continuity is the
documented integrity check.

This command reads local input only and works with collection disabled.

[Bitget v3 protocol references](../../data-feeds.md#bitget-v3-protocol-references)

## Capture Bitget public WebSocket data

Set `real = true` in `[venues.bitget]` in a local copy of the source
configuration. Use an existing real archive directory and choose one
configured spot or USDT perpetual instrument per run. Collection is disabled
in the checked-in configuration.

```sh
glitch-feeds recordings-capture-bitget LIVE_SOURCES.toml ARCHIVE_ROOT BTCUSDT-PERP 120
```

The command accepts 1–300 seconds and closes the socket and flushes data on
expiry, Ctrl-C or SIGTERM. It uses Bitget's fixed public TLS endpoint and
sends one subscription request for `books` and `publicTrade` per connection.
Each run is limited to eight connection attempts, with exponential backoff
and jitter between attempts. For HTTP 429 or 451 the command reports
`blocked` with the HTTP reason and exits immediately. Run one collector per
archive instrument.

The collector sends a text ping every 30 seconds. A missing pong after
five seconds or 45 seconds without a valid book triggers a stale gap. A
disconnect or rejected update also writes a gap. Each reconnect starts with
an empty book and requires a fresh snapshot before applying diffs. The
collector uses the same decimal and sequence validation as the importer.
It reads frames serially, caps frames and assembled messages at 256 KiB,
and flushes the bounded archive batch every second or when full. Socket
backpressure slows reads. Oversized messages trigger a gap and resubscription.

Replay uses the existing recording endpoint and configured top depth, age
and logical payload caps. The command's final JSON includes record counts,
last observation time, receipt-minus-venue time, gaps and reconnects.
Dashboard health still describes the server's collector availability.
The standalone capture command does not start with the server or in mock mode.

## Stream live market data

`glitch-feeds serve --live-sources FILE` connects to the public WebSocket feed
of every venue with `real = true` and records each configured instrument into
the rolling replay archive. It is off in mock mode and in the checked-in
configuration. Copy `config/live-sources.toml`, set `real = true` per venue,
and for Binance add the accepted terms version:

```toml
[venues.binance]
real = true
terms = "binance-terms-of-use-v1"
instruments = ["BTCUSDC", "ETHUSDC", "SOLUSDC", "BTCUSDT", "ETHUSDT", "SOLUSDT"]
```

The loader rejects Binance real mode without that value, any other value, and
`terms` on other venues.

| Venue | Endpoint | Channels |
| --- | --- | --- |
| Hyperliquid | `wss://api.hyperliquid.xyz/ws` | `l2Book`, `trades`, `activeAssetCtx` |
| Coinbase | `wss://ws-feed.exchange.coinbase.com` | `level2_batch`, `matches` |
| Bitget | `wss://ws.bitget.com/v3/ws/public` | `books`, `publicTrade` |
| Binance Spot | `wss://stream.binance.com:9443` | `@depth@100ms`, `@trade`, REST depth snapshot |
| Binance USD-M | `wss://fstream.binance.com` | `@depth@100ms`, `@aggTrade`, REST depth snapshot |

Each instrument has its own connection and uses the importer's decoder and
validation. A rejected frame, sequence break, stale book (45 seconds), missed
pong or disconnect writes a gap, logs the venue, instrument and decoder message
to stderr, and reconnects with a fresh book after a jittered backoff of up to
32 seconds. A session that recorded data resets the backoff. HTTP 418, 429 or
451 on the WebSocket upgrade or the Binance snapshot stops that instrument as
`blocked` until the server restarts. Hyperliquid publishes `l2Book` every few
seconds, so its book count grows slower than its trade count.

## Live sources

Open **Data → Live sources** to see each venue's state, configured instruments,
retention limits and terms. States are **Off**, **Connecting**, **Live** (every
instrument streaming), **Degraded** (some instruments streaming) and
**Blocked** with the reason. Under the state the page shows how many streams
are live, the last message time, the highest receipt-minus-venue latency, and
total reconnects and gaps. It refreshes every five seconds.

Acceptance for managed archive feeds does not grant permission to start
WebSocket collection. Binance live collection needs the `terms` value above.
The **MOCK DATA** badge identifies the offline service mode. Offline replay can
contain recorded events even while the corresponding collector is off.

## Binance WebSocket depth reconstruction

The collection crate can reconstruct a single Binance Spot or USD-M depth
stream from a REST snapshot and raw diff payloads supplied by a caller. The
decoder has no network access. `serve` supplies the transport when Binance
real mode has recorded terms acceptance (see Stream live market data).

Spot uses the diff's first and final update IDs. USD-M requires the first
accepted diff to cover the snapshot ID and subsequent diffs to link through
the previous final update ID. Both replace absolute sizes and remove levels
with zero size. The caller must start buffering before fetching the snapshot,
bind the REST response to the same instrument, and replay the buffer in
receipt order. Supply the original UTC receipt timestamp for each diff. The
decoder reports that time alongside the venue's event timestamp in milliseconds.

Use the documented full snapshot request (5,000 levels on Spot and 1,000 on
USD-M). If a side fills that limit, output stays within its verified price
boundary. If the requested depth would include unknown levels, the decoder
returns a gap and discards local state. Sequence, clock, malformed-message and
overflow errors also discard state. The caller must record the gap and
restart from a fresh snapshot. Depth output is capped at 100 levels per side.
Input payloads are limited to 1 MiB and the reconstructed book holds at most
10,000 levels per side.

[Protocol references](../../data-feeds/binance.md#websocket-depth)

### Test a REST endpoint with an auth reference

For a single operator-run test, add `"auth_ref": "GLITCH_FEED_AUTH"` to the
same feed definition and run:

```sh
glitch-feeds test-rest-endpoint --auth-env auth.env < feed.json
```

On Unix, create a regular UTF-8 file with mode `0600` in a directory you
control. Pass the file directly. The command rejects a symbolic link or named pipe
as the auth file. Use two literal assignments, one for the bearer token and one
for the exact rendered request URL, including its query string:

```dotenv
GLITCH_FEED_AUTH=replace-with-operator-token
GLITCH_FEED_AUTH_URL=https://provider.example.net/candles/ETH%2FUSD?interval=60&from=1735689600000&to=1735693200000
```

The two assignments can appear in either order. The CLI reads them directly
without shell evaluation or environment fallback. The token must contain
16–2048 characters in the bearer-token alphabet. Approval applies to this
exact request, so changing the host, path, instrument or candle window
requires updating the URL in the operator file. Keep credentials and their
file out of source control. The CLI sends the value only in the Authorization
header using the same guarded transport as the public dry run and rejects
samples that echo the token. This command has no registry or archive access.
The dashboard continues to use offline fixtures in mock mode.
