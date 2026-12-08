# Data feeds backend

`glitch-feeds` serves archive coverage and sync job history for local paper and
offline research. The only built-in fetcher is `noop`, which exercises the job
queue without changing any archive. Every feed response sets
`live_eligible=false`.

```sh
cargo build --locked -p glitch-feeds
mkdir -p state
nice -n 10 target/debug/glitch-feeds serve config/data-feeds.toml . state/feeds.sqlite3 127.0.0.1:8080
```

The service binds a numeric loopback address. Open the numeric URL printed by
the listener. The optional last argument sets the worker count (1–16, default
2). Workers inherit the service's niceness. Use a dedicated SQLite path for
this service. One process owns the database at a time. On restart queued jobs
remain available and interrupted running jobs become failed. Job times are Unix
seconds. Queued and running jobs share a unique feed/period key. A repeat sync
after termination can create a new job. If a queued declaration becomes
unavailable, the worker cancels that job.

## Registry and coverage

Each `[[feeds]]` entry declares `id`, `venue`, `source`, `instrument`,
`dataset` (`candles`, `ticks`, or `snapshots`), `interval_minutes`,
`timezone`, and `start` (YYYY-MM-DD, quoted). Intervals divide the UTC day.
The supported timezone is UTC. Optional `session` windows use ISO weekdays
(Monday = 1) and UTC minutes of day. A window is
`{ weekdays = [1, 2, 3, 4, 5], open_minute = 540, close_minute = 1020 }`.
Both boundaries must align to the interval. Split an overnight session across
the two UTC days. Omit sessions for 24-hour coverage. DST and holiday calendars
require a future calendar adapter.

A base feed needs `archive` (relative to the operator-supplied archive root)
and `format`. Use `hyperliquid_candles` for Glitch's legacy v1 mainnet candle
JSON or `timestamp_rows` for a JSON array with integer Unix millisecond
`timestamp_ms` values. Tick and snapshot rows mark the interval containing
their timestamp. Coverage measures timestamp presence. It does not certify price
values, continuous tick receipt, or archived studies' provenance. Publish
archives with atomic file replacement. A missing file contributes no buckets,
and malformed archive data is reported as a coverage error.

A derived feed declares `parent` in place of its archive and format. The
instrument, dataset, venue, source, and session must match the parent. Its
interval must be a larger exact multiple and its start cannot precede the
parent. A derived bucket is covered when every constituent bucket is present.
A base feed can set `fetcher = "noop"` in a test registry. The seed contains no
fetchers.

The [seed registry](../config/data-feeds.toml) lists the ten documented complete
hourly candle archives and seven five-minute archives from the
[expanded batch](experiments/strategy-batch-001.md) and
[pair provenance](experiments/pairs-001-provenance.json). These are archived
perpetual candle grids. Coverage starts at UTC midnight on the documented first
date, so earlier buckets that day can show as gaps. Raw operator archives were
unavailable in this checkout. Other archive families and private inventory
need an operator census and format adapters.

## JSON API

Periods are UTC calendar months in `YYYY-MM`. Buckets are starts in Unix
minutes. Coverage reads the declared archive on each request. Responses include
covered and expected counts and an exact fraction as
`{ "numerator": 1, "denominator": 2 }` (null when no buckets are expected).
Detail responses include the sorted `buckets.expected`, `buckets.covered`,
and `buckets.gaps` lists and job history. Status precedence is active job
(`syncing`), last job or archive error (`failed`), then coverage
(`complete`, `partial`, `empty` or `no-fetcher` for an empty read-only
feed).

| Method and route | Behavior |
| --- | --- |
| `GET /api/feeds?period=2026-09` | Coverage summaries, optionally filtered with `&venue=hyperliquid`. |
| `GET /api/feeds/hl-btc-1h?period=2026-09` | Coverage detail and feed job history. |
| `GET /api/jobs` | Job history in descending ID order. |
| `POST /api/feeds/{id}/sync` | Enqueue for a declared feed with a fetcher. Send `Content-Type: application/json` and `{"period":"2026-09"}`. Returns HTTP 202 and the job ID, or 409 when the feed has no fetcher. |

The server requires the listener's numeric authority as `Host`, and the exact
`http://` origin for sync. It uses no CORS, accepts no client URLs or paths,
rejects unknown body fields and query keys, and caps headers and body size.
The API serves operator-owned archives to local clients. Start it only on a
trusted host.

## Freshness and latency

Both feeds routes report freshness across the full archive and fetch history,
independent of the requested coverage month. `last_bucket_end` is a Unix
millisecond close time. `data_age_seconds` and `lag_intervals` are integer
elapsed seconds and full intervals. A feed with no fetcher is `n/a`; a feed
with an unscheduled fetcher is `not following`. The classifier supports
`live`, `lagging`, and `stalled` for feeds with a keep-fresh schedule. The
registry's optional `max_lag_intervals` and `stall_intervals` default to 2
and 5, respectively. A scheduled feed is stalled after the stall threshold
without a successful keep-fresh fetch, or when it has no successful
keep-fresh fetch yet. Otherwise it is live within the lag threshold and
lagging beyond it. This release has no scheduler, so
`GET /api/health` currently returns `{"feeds":[]}`. When following is active,
it lists only lagging and stalled feed IDs, follow states and ages.

A fetcher declares a live capability (`none`, `poll` or `stream`) and a
poll offset in milliseconds for polling. The API exposes these under
`fetcher_capabilities`. The no-op declares `none` with a null offset. Future
pollers should retrieve after the bucket close plus the declared offset.

The worker context records each successfully retrieved window, including
the original wall-clock retrieval timestamp and measured monotonic source
round-trip duration in milliseconds. Failed requests cannot create a
successful-window record. These measurements are kept in SQLite, keyed to
the job. `ingest_latency_p50_ms` and `ingest_latency_p95_ms` use the
nearest-rank percentile across the 100 most recent distinct fetched bucket
closes. For a repeatedly retrieved bucket, the first measured retrieval
determines ingest latency. `source_rtt_ms` reflects the most recent valid
retrieval. Missing evidence yields null. Future closes and impossible
retrieval timestamps set `clock_skew` and are excluded from the freshness
metrics. Coverage still describes archive timestamp presence.

## Rules for future fetchers

Collection is read-only public market data. Before adding a fetcher, document
its dated source terms and rate limits here. Stop on the first HTTP 429 or
when the request budget is exhausted. HTTP 451 and other geographic blocks
are terminal. Proxy and location changes are prohibited. Paid data requires
owner approval. Wallets, credentials, signing, order entry and execution stay
outside this service.

## Remaining scope for #442

- Census and adapters for other operator archives, including native tick and
  snapshot formats, plus venue timezone, holiday and DST calendars.
- History depth, page size and rate-budget declarations, and sparse coverage
  from successfully fetched empty windows. Add retention-limited and stale
  statuses. The ledger currently supports freshness metrics.
- Capped recurring keep-fresh jobs and schedule metadata. The dashboard and
  public venue fetchers are tracked separately.

## Binance USD-M futures archives

Reviewed 2026-12-08. The USD-M bulk archive on `data.binance.vision` is
subject to the [Binance Vision Dataset Terms](https://github.com/binance/binance-public-data/blob/master/TERMS_AND_CONDITIONS.md)
and [Binance Terms of Use](https://www.binance.com/en/about-legal/terms).
The dataset license is CC BY-NC-SA 4.0 unless otherwise specified. Local
noncommercial backtests are within the stated permitted uses. Redistribution
of derivatives requires attribution and the same license. Commercial use
requires a separate written license. Access or attempted access constitutes
assent to the terms.

The [archive documentation](https://github.com/binance/binance-public-data)
describes the publication cadence and SHA-256 sidecars. It does not publish an
archive-specific request allowance. Glitch uses its shared Binance pacing
limit of 240 weighted requests per rolling minute and at least 100 ms between
requests. The ZIP and checksum each reserve one unit against the CLI's
155-attempt budget. The first HTTP 429 or access denial ends the run.
USD-M collection uses the bulk archive only. Live eligibility is false.

```sh
cargo run --locked -p glitch-collect --bin backfill-binance -- --usd-m klines BTCUSDT 1h 2025-01 /tmp/glitch-binance
cargo run --locked -p glitch-collect --bin backfill-binance -- --usd-m markPriceKlines ETHUSDT 1h 2025-01-01 /tmp/glitch-binance
cargo run --locked -p glitch-collect --bin backfill-binance -- --usd-m fundingRate SOLUSDT 2025-01 /tmp/glitch-binance
```

All three datasets accept BTCUSDT, ETHUSDT and SOLUSDT. Specify a complete
UTC month or day. A current month request tries completed daily units.
Publication varies by dataset and cadence. Prefer monthly units for funding.
An unpublished unit reports a missing archive and can be retried later.

USD-M timestamps are in milliseconds. The spot-only January 2025 unit
change does not apply. Both candle datasets enforce complete coverage,
OHLC validation and the shared archive jump policy. Binance labels the
non-price fields in [mark-price bars](https://developers.binance.com/docs/derivatives/usds-margined-futures/market-data/rest-api/Mark-Price-Kline-Candlestick-Data)
as ignored. Glitch uses a zero placeholder for the research archive's
required volume field. A mark-price bar provides no traded volume evidence.

The `usd-m-<dataset>-` filename prefix separates futures from Spot and from
the other futures datasets. Accepted units have a provenance sidecar with
the original URLs, checksums and request timing. A repeat run verifies the
saved payload hash before reusing it. Funding payloads keep signed decimal
rates, the reported cadence and the exact calculation timestamp. Validation
checks the requested UTC window, chronological settlement hours and missing
slots against the reported cadence. A cadence change can match either
adjacent record's interval. `Unit::load_funding` checks the saved hash and
returns typed carry funding inputs without filling gaps or resampling rates.
Research consumers must account at the actual settlement cadence. The
existing hourly Hyperliquid carry replay still requires hourly funding and
cannot directly replay an eight-hour Binance funding series.
