# Coinbase Exchange candles

Reviewed 2026-12-08. The [Coinbase Market Data Terms](https://www.coinbase.com/legal/market_data)
allow personal or internal research subject to their restrictions, including
limits on redistribution, benchmark and valuation use, and AI/ML use. Access
binds the user to the terms. Run the collector only if authorized to do so and
keep the raw files and derived results local. The committed fixtures use synthetic
values in the documented response format.

The [Exchange REST public limit](https://docs.cdp.coinbase.com/exchange/rest-api/rate-limits)
is 10 requests/second per IP with bursts up to 15. The collector shares a separate
Coinbase allowance of 60 attempts per rolling minute among local Glitch processes,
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
