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
- Declared fetcher capabilities and a durable successful-window ledger for
  sparse sources, including empty results, with retention-limited and stale
  statuses. A no-op job only tests queue plumbing.
- Capped recurring keep-fresh jobs and schedule metadata. The dashboard and
  public venue fetchers are tracked separately.
