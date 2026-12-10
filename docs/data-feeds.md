# Data feeds backend

`glitch-feeds` serves archive coverage and sync job history for local paper and
offline research. glitch is crypto-first and includes RWA market data and research
on crypto venues. News and Companies cover crypto only. Registry entries default
to `class = "crypto"`. Set `class = "rwa"` for tokenized or synthetic real-world
assets, such as Hyperliquid xyz commodities, equities, and indices. Feed and
archive APIs expose the class on the feed object. Backtest archive entries expose
it alongside their coverage ranges. The dashboard starts with all asset classes.

Coinbase Exchange candles can be synced through the queue.
`noop` exercises the queue in test registries. Every feed response sets
`live_eligible=false`.

```sh
cargo build --locked -p glitch-feeds
mkdir -p state
nice -n 10 target/debug/glitch-feeds serve config/data-feeds.toml . state/feeds.sqlite3 127.0.0.1:8080
```

The service defaults to `127.0.0.1:8080`. Use a numeric loopback or Tailscale
socket address. Tailscale ranges are `100.64.0.0/10` and `fd7a:115c:a1e0::/48`.
Optional positional arguments after the bind address set the worker count
(1–16, default 2) and the minimum free archive bytes (default 1 GiB). The
explicit `--allow-wildcard` switch requires a `--proxy-token-file` and permits
`0.0.0.0` with at least one
`--allowed-host`. Use it only with network isolation that limits ingress to
the tailnet. Host and Origin checks do not authenticate clients. A registry
with real fetchers requires the service to run at niceness 10 or higher.
Workers inherit that priority. Use a dedicated SQLite path and archive root
together. One process owns the database at a time. On restart queued jobs
remain available and interrupted running jobs become failed. Job times are Unix
seconds. Queued and running jobs share a unique feed/period key. Only one job
per feed runs at a time. A repeat sync
after termination can create a new job. If a queued declaration becomes
unavailable, the worker cancels that job.

The [market data API](market-data-api.md) serves the mock venue catalog, books,
trades, candles, stats, size quotes and cumulative depth from the same server.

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

A static base feed needs `archive` (relative to the operator-supplied archive root)
and `format`. Use `hyperliquid_candles` for glitch's legacy v1 mainnet candle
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
A base feed can set `fetcher = "noop"` in a test registry.
The four Coinbase entries use `fetcher = "coinbase_candles"` and declare a
per-feed archive `byte_budget`. Use a new feed ID when changing a product or
interval. Keep the validated files and SQLite ledger together when moving or
restoring an archive. See [Coinbase runner smoke](data-feeds/coinbase.md#runner-smoke).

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
minutes. Static coverage reads the declared archive on each request. Coinbase
coverage reads completed fetch windows from SQLite, including successful empty
responses. It expects only completed UTC days. Responses include
covered and expected counts and an exact fraction as
`{ "numerator": 1, "denominator": 2 }` (null when no buckets are expected).
Detail responses include the sorted `buckets.expected`, `buckets.covered`,
and `buckets.gaps` lists and job history. Status precedence is active job
(`syncing`), last job or archive error (`failed`), then coverage
(`complete`, `partial`, `empty` or `no-fetcher` for an empty read-only
feed). A fully fetched current Coinbase month reports `stale` if no
candle closed during the last completed UTC day.

| Method and route | Behavior |
| --- | --- |
| `GET /api/feeds` or `GET /api/feeds/{id}` | Follow and freshness metrics without a historical period. |
| `PATCH /api/feeds/{id}/follow` | Send `{"following":false}` to pause a configured schedule or `true` to resume. A job already running can finish. |
| `GET /api/datasets?period=2026-09` or `GET /api/datasets/{dataset_id}?period=2026-09` | Browse coverage and read gap ranges and recorded quarantine reasons. The dataset ID is the existing archive series ID. |
| `PATCH /api/datasets/{dataset_id}` | Set a display label with `{"label":"BTC reference candles"}`. Labels apply across date ranges. |
| `DELETE /api/datasets/{dataset_id}` | Hide the series from Archive and the backtest picker. Files, job history, live following and explicit legacy `feed_id` reads are preserved. |
| `GET /api/backfills` | Manual backfill job history. |
| `POST /api/backfills` | Send `{"dataset_id":"hl-btc-1h","period":"2026-09"}` to queue a backfill for a series with a fetcher. A follow schedule is optional. Cancel with the jobs endpoint. Retry by submitting the same selection. |
| `GET /api/feeds?period=2026-09` | Legacy coverage summaries, optionally filtered with `&venue=hyperliquid`. |
| `GET /api/feeds/hl-btc-1h?period=2026-09` | Legacy coverage detail and feed job history. |
| `GET /api/jobs` | Job history in descending ID order, declared keep-fresh schedules and `cancel_queued: true`. |
| `POST /api/jobs/{id}/cancel` | Cancel a queued job with an empty body. Returns HTTP 200 and `{"cancelled":true}` (also on repeat), 409 if the job is running or finished, or 404 for an unknown job. Uses the same Origin requirement as Sync. |
| `GET /api/health` | Only lagging and stalled feeds, with IDs, follow states and ages. |
| `POST /api/feeds/{id}/sync` | Enqueue for a declared feed with a fetcher. Send `Content-Type: application/json` and `{"period":"2026-09"}`. Returns HTTP 202 and the job ID, or 409 when the feed has no fetcher. |

Requests must use the listener's HTTP authority or a DNS name configured with
the repeatable `--allowed-host HOST` for a TLS-terminating reverse proxy on
standard HTTPS port 443. Preserve the client Host at the proxy. The server
ignores forwarded host and protocol headers. An Origin, if present, must
match the same Host and its expected scheme exactly. Sync always requires
that Origin. The service sends no CORS headers, rejects unknown body fields
and query keys, and caps headers and body size.

## Tailnet dashboard

Pass `--web-dir /absolute/path/to/glitch-web/dist` after building the dashboard.
Point it at the build output only. The process loads a snapshot of the
bundle at startup. Restart it after replacing a build. Strategies, Data,
and Containers support direct navigation, including their detail routes. Missing assets and unknown API routes return 404. Use relative
`/api/…` URLs in the dashboard so reads and sync share the page's origin.

Example systemd user unit (`~/.config/systemd/user/glitch-feeds.service`).
Replace the checkout and tailnet address with the operator's values. Create
the state directory before starting the unit.

```ini
[Unit]
Description=glitch research data feeds

[Service]
Type=simple
WorkingDirectory=%h/glitch
ExecStart=%h/glitch/target/release/glitch-feeds serve config/data-feeds.toml . state/feeds.sqlite3 100.64.0.10:8080 2 --allowed-host glitch.droak.sh --web-dir ../glitch-web/dist
Nice=10
Restart=on-failure
RestartSec=5s

[Install]
WantedBy=default.target
```

Example Caddy site. Use the actual host's Tailscale address in `bind` and
the upstreams. The Caddy container must share the network namespace that has
the Tailscale address (for example via host networking), or use an equivalent
tailnet-only ingress setup. Use private DNS for the site and the operator's
existing TLS configuration. Keep Caddy and both upstream ports reachable
only over the tailnet, with access limited to trusted clients.

Run the existing lab viewer separately on the same Tailscale address at
port 8081 with the dashboard bundle for legacy study page links. Route
`/api/lab/*` and the old study page URLs to it. Its Host check still expects
its own numeric authority. New Strategies and Data pages use the feeds
bundle and request Lab evidence through the same-origin API. Container
pages and `/api/system/*` require the admin gateway described in the dashboard README.

```caddyfile
glitch.droak.sh {
    bind 100.64.0.10
    @studies path /api/lab/* /studies /studies/* /runs /run/* /funnel /ledger /compare /series-quality /maker-competition
    handle @studies {
        reverse_proxy 100.64.0.10:8081 {
            header_up Host 100.64.0.10:8081
        }
    }
    handle {
        reverse_proxy 100.64.0.10:8080
    }
}
```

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
lagging beyond it. `last_scheduled_success_ms` is the latest usable retrieval
timestamp for an exact scheduled bucket whose job completed successfully.
Manual, failed, interrupted and no-op jobs cannot refresh this timestamp.
`GET /api/health` returns `{"feeds":[]}` when there are no lagging or stalled
feeds.

A fetcher declares a live capability (`none`, `poll` or `stream`) and a
poll offset in milliseconds for polling. The API exposes these under
`fetcher_capabilities`. The no-op declares `none` with a null offset. The registry can schedule it to
exercise the runner offline. The seed registry leaves schedules disabled
until public venue adapters are wired into the runner (#459).

Only `noop` feeds accept `keep_fresh` for now. Coinbase syncs are manual.
To declare a schedule, add this inline table to a `noop` base feed:

```toml
keep_fresh = { interval_minutes = 1, poll_offset_ms = 2000 }
```

This example targets the previous one-minute candle at two seconds past each
UTC minute. The cadence must be a multiple of the feed bucket and divide the
UTC day. The offset must be nonnegative and smaller than one feed bucket.
The registry accepts at most 16 schedules, each with a minimum cadence of one
minute. Schedules use the latest due slot only, respect the feed's start and
session, and skip earlier slots after downtime. The worker persists each
scheduled attempt before calling the fetcher and never retries the same slot,
including after restart or clock rewind. Scheduled attempts share the worker
cap and wait while a sync is active for that feed. A bucket ending at midnight
belongs to the month in which it started.

Scheduled jobs expose `scheduled_bucket_end_ms` and `scheduled_due_ms` in
job history. Both are null for manual jobs. `GET /api/jobs` includes the
configured feed IDs, cadences and offsets in `schedules`.

The optional top-level `disk_floor_bytes` defaults to 1 GiB and must be
positive. Before each scheduled job, the worker checks free space on the
archive root and job database filesystems with GNU `df`. Low space or a
failed check prevents the job from starting. Schedules resume automatically
when space recovers.

The worker context records each successfully retrieved window, including
the original wall-clock retrieval timestamp and measured monotonic source
round-trip duration in milliseconds. Failed requests cannot create a
successful-window record. These measurements are kept in SQLite, keyed to
the job. `ingest_latency_p50_ms` and `ingest_latency_p95_ms` use the
nearest-rank percentile across the 100 most recent distinct sampled bucket
closes. Coinbase samples the last actual candle close per page when present. For a repeatedly retrieved bucket, the first measured retrieval
determines ingest latency. `source_rtt_ms` reflects the most recent valid
retrieval. Missing evidence yields null. Future archive timestamps or closes and impossible
retrieval timestamps set `clock_skew` and are excluded from the freshness
metrics.

Feed detail reports `quarantine_reasons` for the selected period. The service
records typed collector quarantine failures when finishing a job and returns
distinct reasons from jobs with those same UTC boundaries, including after a
retry. Other failures
appear in job history. Existing jobs retain their recorded errors without
inferring quarantine from historical error text.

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
- Connect real Hyperliquid collection to the queue with retention-limited coverage.
- Extend scheduled collection beyond the built-in and managed mock feeds.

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
archive-specific request allowance. glitch uses its shared Binance pacing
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

In **Add feed**, choose Binance USD-M trade candles, mark-price candles or
funding. Select one or more symbols and the applicable intervals. One create
action adds the selected combinations, up to the managed registry limit.
The operator must read and accept the linked dataset terms before the
dashboard can create Binance feeds. Mock mode uses generated wire data and
makes no Binance requests.

Trade and mark-price candles backfill completed UTC days. Funding uses
complete UTC calendar months. Set the start date to the first of a month
and select a completed month in Archive. Funding coverage counts archive
hours verified by the funding parser. Settlement timestamps and rates are
preserved at their original cadence. Unpublished archives report a missing
unit and can be retried after publication.

For dashboard-managed Hyperliquid candles in mock mode, select **Keep fresh
in mock mode** when adding a feed. The scheduler fetches the latest eligible
closed bucket after a five-second offset. The Feeds detail shows follow
state, ingest latency and source round-trip time. Use Stop following to
pause the schedule or disable the feed to stop all collection.

USD-M timestamps are in milliseconds. The spot-only January 2025 unit
change does not apply. Both candle datasets enforce complete coverage,
OHLC validation and the shared archive jump policy. Binance labels the
non-price fields in [mark-price bars](https://developers.binance.com/docs/derivatives/usds-margined-futures/market-data/rest-api/Mark-Price-Kline-Candlestick-Data)
as ignored. glitch uses a zero placeholder for the research archive's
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

## Dashboard-managed Coinbase feeds

On the feed service dashboard, choose **Add feed**, then select Coinbase
Exchange, BTC-USD or ETH-USD, a 1m or 60m interval, and a UTC start date
on or after 2020-01-01. Use a unique ID starting with `user-`. Select a
month and press **Sync** to collect its completed UTC days. The service
uses the existing Coinbase public HTTPS endpoint and the same request
pacing, archive budget, and evidence calculations as built-in Coinbase
feeds. An HTTP 429 marks a managed feed stalled and cancels its queued
jobs. A new manual Sync can retry after the source recovers.

Use the feed detail to disable, enable, or remove a managed feed. Disable
and remove cancel queued syncs and wait for any running sync to finish
before the operator can retry the operation. Removing a feed hides it from
the registry while retaining its ID, archive and job evidence. The active
registry allows 16 managed feeds. Built-in declarations remain read-only.

The feed service initializes the `user_feeds` table in its jobs SQLite
database. `GET /api/connectors` describes the accepted Coinbase creation
parameters. Writes require the same Host and Origin authorization as Sync.

Use the [mock feed dashboard](data-feeds/mock.md) to exercise connector setup and coverage with simulated provider responses.

## Strategy drafts and backtest trials

The feeds server keeps drafts and trial history in its jobs SQLite database. The
existing Host and Origin checks apply to these routes. The breakout and funding
starters are available under IDs `breakout` and `funding`. Copy their source
into a new draft to edit it.

| Method and route | Request and response |
| --- | --- |
| `GET /api/strategies` | Returns `{strategies}` with IDs, names, current version hashes and `read_only`. |
| `POST /api/strategies` | Accepts `{name, source}` and returns the new draft with status 201. |
| `GET /api/strategies/{id}` | Returns the draft, its current `source` and the available version hashes in `versions`. |
| `PUT /api/strategies/{id}` | Accepts `{source}` and returns the updated draft. Identical source reuses its SHA-256 version. |
| `DELETE /api/strategies/{id}` | Hides the draft and prevents new trials. Already accepted trials and sources remain available to the worker. |
| `POST /api/strategies/{id}/backtests` | Accepts `{version, feed_id, start, end, fee_bps, params}` and returns `{backtest_id}` with status 202. |
| `GET /api/backtests` | Returns up to 50 trial summaries with an optional `strategy_id` filter. Pass `next_before` as `before` to fetch the next page. |
| `GET /api/backtests/{id}` | Returns state, request, hashes, trial number, log, error and result series. Failed and cancelled runs have a null summary and empty series. |
| `POST /api/backtests/{id}/cancel` | Cancels a queued trial immediately or requests cooperative cancellation of a running trial. |

Backtest timestamps are UTC Unix milliseconds. The requested range is
hour-aligned and half-open, with a span of 2 to 512 hours. Fees are numeric
basis points below 10,000 and parameters are a JSON object or null. The initial selector
accepts configured hourly Hyperliquid candle archives. It resolves the ID
to a local archive reference at enqueue time. Pass the `dataset_id` from
`/api/archive` in the existing `feed_id` field. The runner requires complete
hourly candles and funding and records the SHA-256 of the selected OHLC and
funding rows. It makes no network requests.

Each accepted trial uses its global journal ID as the trial number, including
trials recorded before global numbering. Failed, interrupted and cancelled
trials count across drafts and versions.
The response labels mock selections with `mock: true`, and `live_eligible`
is always false. Limits include 8 KiB per source, 64 versions per draft, 128
user drafts including deleted drafts, 32 active trials, 4,096 total trials,
8 KiB of log, and 512 KiB per persisted result. The range cap leaves room for both full
series and up to two fills per hour.

The worker runs one trial at a time through the [strategy sandbox](strategy-sandbox.md).
On success the response includes native next-open fills, bar-close equity in
USDC, signed fractional return and drawdown, closed trades, and the sample
hourly Sharpe ratio (zero risk-free rate, unannualized, null for zero variance).
The paper model uses 10,000 USDC starting equity, 25% exposure, a 10 USDC
minimum notional, five quantity decimals, the requested fee, zero slippage,
and the archived funding observations. These are shared paper assumptions for
the first hourly adapter.

Mock mode writes a deterministic 48-hour replay fixture beginning at each
eligible hourly declaration's start date. For the built-in BTC hourly archive,
use `hl-btc-1h`, 2026-02-27 00:00 UTC through 2026-03-01 00:00 UTC, with the
end exclusive. This archived fixture is separate from simulated provider
backfill jobs. Fixture files carry a mock marker and a synthetic source identity.
Real workers reject those files even when copied into a real archive root.

The dashboard lists pairs at `/markets`, compares venues at `/markets/{pair}`,
and opens a venue at `/markets/{pair}/{venue}`. Existing `/data/markets` links
redirect. The real catalog lists registered Hyperliquid xyz RWA markets with
links to their archive datasets, even when live providers are disabled. Those
archive entries do not supply streaming market data. The offline mock market
catalog contains crypto pairs only.

## Operator EVM RPC check

The feeds server keeps AMM and pAMM market routes on offline fixtures. To
verify an operator-selected EVM endpoint separately, create a local TOML file
and run the explicit read-only check.

```toml
chain_id = 1
endpoint = "https://rpc.example.com/ethereum"
contracts = ["0x0000000000000000000000000000000000000001"]
```

```sh
glitch-feeds evm-rpc-check /path/to/evm-rpc.toml
```

Replace the placeholder endpoint and contract with operator-verified values.
Use the numeric EVM chain ID and list each permitted pool, quoter or log
emitter address. There is no default configuration. Keep the file outside
version control and restrict its permissions if the provider URL contains a
path or query credential. The check verifies the reported chain ID, fetches a
block number and checks that the returned header has that number. It prints
only chain ID, block number and source time. It does not call any contract.

The shared transport accepts only `eth_chainId`, `eth_blockNumber`,
`eth_getBlockByNumber` without expanded transactions, `eth_call` with
calldata and either a numeric block or a canonical EIP-1898 block hash,
and `eth_getLogs` for one configured contract, block hash and event topic.
A pAMM quote batch reads the height once and resolves the hash from that
block header. All pAMM calls and logs use that hash. Both commands trust
the provider for the returned chain data.

The client uses HTTPS with certificate validation and does not follow
redirects or use proxy settings. It rejects nonpublic IP literals and DNS
answers, including mixed public and private answers, and passes only the
validated addresses to the connector. All transport instances in the
process serialize requests with at least 250 ms between starts. Each
request has a five-second network deadline and a 1 MiB response cap. The
first HTTP 429 stops further reads on that client instance without retrying.
RPC diagnostics use fixed error categories and omit the URL and provider
error text.

### Collect a configured pAMM snapshot

The one-shot sampler uses the same RPC configuration as the endpoint check
and a separate ladder file. Replace the illustrative addresses with verified
addresses for the configured chain. Include each quoter and optional pool in
the RPC file's `contracts` allowlist.

```toml
base_token = "0x0000000000000000000000000000000000000004"
quote_token = "0x0000000000000000000000000000000000000005"
base_inputs = ["100000000000000000", "1000000000000000000"]
quote_inputs = ["250000000", "2500000000"]

[[venues]]
id = "example-pamm"
quoter = "0x0000000000000000000000000000000000000001"
abi = "quoter_v2"
fee_pips = 500

# Omit this table if no compatible single-pool Swap event is available.
[venues.swaps]
v3_pool = "0x0000000000000000000000000000000000000003"
token0_is_base = false
```

```sh
glitch-feeds evm-pamm-sample /path/to/evm-rpc.toml /path/to/ladder.toml
```

Use strictly increasing positive decimal strings in atomic input units, up to
eight sizes per direction and eight venues per batch. Only the QuoterV2
exact-input ABI and optional v3 Swap event layout are supported. The operator
verifies the contract ABI and pool token order. The JSON report preserves the
exact sampled inputs, outputs, errors, source timestamp and common block hash.
A provider that rejects the hash selector yields failed observations. The gas
estimate covers quoter gas times the block base fee. Configured fee pips are
an ABI argument. Itemized fees and executed transaction gas are unavailable.
The command writes the observation to stdout and leaves the server's AMM and
pAMM routes on mock fixtures.

## Bitget v3 protocol references

[Bitget v3 connection and limits](https://www.bitget.com/docs/uta/quick-start#websocket) ·
[Bitget v3 depth](https://www.bitget.com/docs/uta/websocket/public/Order-Book-Channel) ·
[Bitget v3 trades](https://www.bitget.com/docs/uta/websocket/public/New-Trades-Channel) ·
[Bitget v3 changelog](https://www.bitget.com/legacy-docs/uta/changelog)
