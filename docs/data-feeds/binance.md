# Binance Spot klines

Reviewed 2026-12-08. Binance Vision provides free market data for specified
noncommercial uses, including personal historical backtests and noncommercial
open-source evaluations. The dataset license is CC BY-NC-SA 4.0 unless otherwise
specified. Redistribution of derivatives requires Binance Vision attribution
and the same license. Commercial use requires a separate written license.
Access or attempted access constitutes assent to the dataset terms and the
supplemental Binance Terms of Use. Keep glitch's collected data local to
noncommercial offline research. Live eligibility is false.

- [Binance Vision Dataset Terms, v1.0, August 26, 2026](https://github.com/binance/binance-public-data/blob/master/TERMS_AND_CONDITIONS.md)
- [Binance Terms of Use](https://www.binance.com/en/about-legal/terms)
- [Archive layout, publication schedule and SHA-256 sidecars](https://github.com/binance/binance-public-data)
- [Public market-data host and methods](https://github.com/binance/binance-spot-api-docs/blob/master/faqs/market_data_only.md)
- [REST endpoint weights and IP-based limits](https://github.com/binance/binance-spot-api-docs/blob/master/rest-api.md#klinecandlestick-data)

Binance documents daily publication the following day and monthly publication
on the first Monday of the following month. Spot archive timestamps changed
from milliseconds to microseconds on 2025-01-01. The collector uses the shared
file-backed pacer with a Binance-specific allowance of 240 weight per rolling
minute and 100 ms minimum spacing. Archive requests each reserve one unit.
Public REST klines cost two units per request and allow up to 1,000 rows.
Collection stops on a rate limit or access denial.

## Local backfill

After reviewing the terms, use a local directory outside version control.
The command requires Info-ZIP `unzip` on PATH. It streams the expected CSV
member only, after validating the ZIP against Binance's checksum.

```sh
cargo run --locked -p glitch-collect --bin backfill-binance -- BTCUSDT 1m 2025-01 /tmp/glitch-binance-smoke
```

A successful January 2025 run reports 44,640 candles. Run the same command
again against the same directory to verify that the covered unit is reused.
A historical month is one archive unit. For the current month each completed
UTC day is a unit. The collector walks newest to oldest and uses the public
REST endpoint for missing days at the tail until it finds a published daily
archive. An interior missing day is reported as a failure. The active UTC day
is excluded.

Each accepted unit writes the existing research archive JSON plus a
provenance JSON file with full OHLCV, source URLs, UTC receipt times, SHA-256
hashes, and archive-gap evidence. The research archive uses the candle open
as observation time and the first millisecond after close as availability
time. The quarantine validator runs independently per unit with its existing
jump policy and an interval-sized maximum gap. The collector also enforces
the unit's start and end boundaries. A rejected unit reports its reason and
can be retried. Neighboring units can complete independently. Offline test
fixtures are synthetic, shaped to the documented Binance format.

## Freshness and latency

The public feed declares `live: poll` with a 5,000 ms offset after each
bucket boundary. The offset gives the REST database time to expose the closed
bucket and is a scheduling choice, not a measured venue guarantee.
`Collector::poll` takes the bucket's UTC open and collects that single
bucket at or after the offset. The caller supplies the schedule.

The per-unit `*.fetch.jsonl` ledger records request window bounds (exclusive
end), retrieval UTC milliseconds and monotonic HTTP round-trip milliseconds.
Successful response timing includes receipt of the full response, excludes
pacing wait and parsing, and is recorded separately for the ZIP, checksum,
and each REST page. A response rejected during parsing remains in the ledger.
Candles retain the exact venue close in UTC microseconds, including the
source's millisecond precision for REST and pre-2025 ZIPs. #442 can use the
bucket boundary and retrieval time to compute ingest latency independently
of HTTP round-trip time. Polling public data leaves trading eligibility false.

Dashboard-managed Spot feeds accept symbols such as `ETHUSDT` in Add feed.
Enter the Binance symbol without a separator. The registry checks its format
(2–32 uppercase ASCII letters or digits) at creation. Sync checks data
availability when it fetches the selected period from Binance. Choose a start
date when the pair was trading on Binance.

## WebSocket depth

- [Spot diff depth and snapshot procedure](https://github.com/binance/binance-spot-api-docs/blob/master/web-socket-streams.md#how-to-manage-a-local-order-book-correctly)
- [USD-M diff depth and snapshot procedure](https://developers.binance.com/docs/derivatives/usds-margined-futures/websocket-market-streams/How-to-manage-a-local-order-book-correctly)

## WebSocket trades

- [Spot stream format](https://developers.binance.com/en/docs/catalog/core-trading-spot-trading/api/ws-streams/~)
- [USD-M depth synchronization](https://developers.binance.com/en/docs/products/derivatives-trading-usds-futures/websocket-market-streams/How-to-manage-a-local-order-book-correctly)
- [USD-M aggregate trade format](https://developers.binance.com/docs/derivatives/usds-margined-futures/websocket-market-streams/Aggregate-Trade-Streams)
