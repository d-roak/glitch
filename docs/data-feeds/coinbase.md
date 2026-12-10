# Coinbase Exchange candles

Reviewed 2026-12-08. The [Coinbase Market Data Terms](https://www.coinbase.com/legal/market_data)
allow personal or internal research subject to their restrictions, including
limits on redistribution, benchmark and valuation use, and AI/ML use. Access
binds the user to the terms. Run the collector only if authorized to do so and
keep the raw files and derived results local. The committed fixtures use synthetic
values in the documented response format.

The [Exchange REST public limit](https://docs.cdp.coinbase.com/exchange/rest-api/rate-limits)
is 10 requests/second per IP with bursts up to 15. The collector shares a separate
Coinbase allowance of 60 attempts per rolling minute among local glitch processes,
with at least one second between admissions.
Each run has a caller-declared budget. HTTP 429 or a geographic block ends the run.
The client uses the public host directly, with redirects and retries disabled.

The [candle endpoint](https://docs.cdp.coinbase.com/api-reference/exchange-api/rest-api/products/get-product-candles)
serves at most 300 buckets per call and may return candles before the requested
start. It omits buckets without trades and warns that historical data may be
incomplete. The supported spot products are BTC-USD, ETH-USD and SOL-USD. The
supported intervals in seconds are 60, 300, 900, 3600, 21600 and 86400.
All collection is research-only. Live eligibility is false.

## One-week smoke command

Use an aligned historical half-open UTC window. The example requests 2026-01-01
through 2026-01-08. It plans 34 windows for 10,080 possible one-minute buckets.

```sh
cargo run --locked -p glitch-collect --bin backfill-coinbase -- \
  BTC-USD 60 1767225600 1767830400 40 datasets/coinbase
```

Re-run the same command and output directory to resume. Each completed window
records its exact request, UTC retrieval time, monotonic HTTP round-trip time
(excluding pacing), SHA-256 integrity digest, raw response
and normalized OHLCV rows. A completed empty window records zero rows. Coverage
means a successful fetch of that window. Coinbase's historical completeness
warning still applies. The digest binds the raw response to its window, product, granularity and both
timing fields. Coinbase does not supply a response checksum. The collector validates and re-normalizes a
saved response before reusing it. Prices use exact decimal text, volume is base
asset volume, and receipt time is evidence of availability to this collector.

## Freshness metadata

The source declares live capability `poll` with a 10-second offset after
bucket close. The offset is an initial scheduling choice, without a Coinbase
publication guarantee. Each candle preserves the UTC bucket close as the
venue's bucket start plus the declared interval. The shared runner can use
bucket close and retrieval time to compute ingest latency and follow state.
HTTP round-trip time measures transport separately. An empty successful
window provides retrieval timing with no candle close to compare.

## Runner smoke

After reviewing the terms above, create a local registry with a single day
of historical hourly data. The runner requests one page of 24 possible candles.
Use a scratch archive and its own SQLite database.

```sh
smoke_dir="$(mktemp -d)"
cat > "$smoke_dir/registry.toml" <<'TOML'
[[feeds]]
id = "cb-btc-1h"
venue = "coinbase"
source = "coinbase-exchange"
instrument = "BTC-USD"
dataset = "candles"
interval_minutes = 60
timezone = "UTC"
start = "2026-01-31"
fetcher = "coinbase_candles"
byte_budget = 4194304
TOML
cargo build --locked -p glitch-feeds
nice -n 10 "$(cargo metadata --locked --offline --no-deps --format-version 1 |
    python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/debug/glitch-feeds" \
    serve "$smoke_dir/registry.toml" "$smoke_dir/archive" "$smoke_dir/jobs.sqlite3" \
    127.0.0.1:8080 1 1073741824
```

From another terminal, queue the sync and inspect the resulting job and ledger
coverage. Repeat the POST after the first job finishes to verify reuse.

```sh
curl --fail-with-body -sS http://127.0.0.1:8080/api/feeds/cb-btc-1h/sync \
    -H 'Origin: http://127.0.0.1:8080' -H 'Content-Type: application/json' \
    --data '{"period":"2026-01"}'
curl --fail-with-body -sS 'http://127.0.0.1:8080/api/feeds/cb-btc-1h?period=2026-01'
```

The seeded BTC and ETH 1m and 1h feeds use a conservative 2020-01-01
start. Monthly jobs snapshot completed UTC days at enqueue and split each
day into windows of up to 300 buckets. A one-minute job can spend at most
155 HTTP attempts. Each saved page is revalidated on resume. The runner
records the successful window after its file is durable, then advances the
progress counter. A failed or quarantined page leaves a gap. Empty responses
add coverage and timing evidence without creating candle observations.

## Offline Exchange WebSocket replay

`glitch-feeds recordings-import-coinbase LIVE_SOURCES.toml ARCHIVE_ROOT INSTRUMENT`
reads a bounded single-product NDJSON capture from stdin. It starts no network
client. Use only a capture you are authorized to keep under the market data
terms above, and honor the geographic restrictions that apply to your
location. The supported spot products are BTC-USD, ETH-USD and SOL-USD.

The wire format follows the [Exchange WebSocket channels](https://docs.cdp.coinbase.com/exchange/websocket-feed/channels).
Public `level2_batch` uses the `level2` schema. The snapshot initializes the
full in-memory book. An update replaces the size at a price, and a zero size
removes the level. Replay exposes the configured top-N on each side. Locked,
crossed and one-sided books are rejected. The `matches` channel gives the
maker side, which the importer reverses to record the aggressor. `last_match`
seeds the expected trade ID without creating a trade. A discontinuity in
observed trade IDs records a gap. The book messages do not carry a sequence
or checksum. Missing book frames and missing trailing trades cannot be
inferred from a capture alone.

Each line has a UTC receipt timestamp in epoch milliseconds and an
observation. For a data frame put the original text JSON in `payload`. Use a
disconnect observation when the capture detects a break. For example, the
following synthetic frames use illustrative receipt times.

```json
{"received_ms":1767225601000,"observation":{"kind":"frame","payload":"{\"type\":\"snapshot\",\"product_id\":\"BTC-USD\",\"bids\":[[\"10\",\"2\"]],\"asks\":[[\"11\",\"3\"]]}"}}
{"received_ms":1767225602000,"observation":{"kind":"disconnect"}}
```

Receipts must be ordered and within the configured archive retention window.
Venue times on updates and trades preserve millisecond precision and are
checked independently. Snapshots and gaps use receipt time. Each import
starts with a capture boundary and resets prior sequence and venue clocks.
A gap clears the in-memory book, so a new snapshot must precede further
updates. Channel messages without an importer handler are skipped.

The input cap is 8 MiB, the decoded frame cap is 2 MiB and the local book cap
is 32,768 price levels per side. Oversized frames or books record an overflow
gap. The existing recording layer applies its 256 KiB normalized batch cap
and configured age and payload retention. A capture that exceeds the batch
cap or has invalid receipt metadata is rejected in full. Submit shorter
captures starting from fresh snapshots when needed.
