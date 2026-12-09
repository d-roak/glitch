---
title: "Binance data"
description: "Choose bulk spot, futures trade, mark-price, or funding data for research."
order: 130
---

# Binance data

| Dataset | Coverage unit |
| --- | --- |
| Spot trade candles | Completed UTC days through managed Sync |
| USD-M trade candles | Completed UTC days for BTCUSDT, ETHUSDT and SOLUSDT |
| USD-M mark-price candles | Same futures symbols and day units. The zero volume placeholder carries no traded volume evidence. |
| USD-M funding | Completed UTC months for the same symbols. Preserve the reported settlement timestamps and cadence. |

Spot archive timestamp decoding accounts for the switch to microseconds in
January 2025. The USD-M candle inputs use milliseconds.
An unpublished unit can be missing even after the time window has ended.
Read [Source terms](terms.md) before creating managed feeds.

Markets shows a synthetic BTCUSDC spot book, candles and trades in mock
mode. Its USDC/USD conversion is a fixed fixture assumption.

[Spot collection reference](../../data-feeds/binance.md) · [USD-M archive reference](../../data-feeds.md#binance-usd-m-futures-archives)

## Replay captured depth and trades

The offline importer accepts Spot diff depth and individual trade messages
for BTCUSDC, ETHUSDC and SOLUSDC, and USD-M diff depth and aggregate trade
messages for BTCUSDT, ETHUSDT and SOLUSDT. Each symbol has a separate replay
stream, for example `/api/markets/recordings/binance/BTCUSDT`. Binance real
mode remains disabled pending recorded terms acceptance.

```sh
glitch-feeds recordings-import-binance config/live-sources.toml ARCHIVE_ROOT BTCUSDT < capture.ndjson
```

Each NDJSON line contains `received_ms` (UTC milliseconds) and an
`observation` object:

| Observation kind | Additional field | Meaning |
| --- | --- | --- |
| `start` | `snapshot` | JSON string containing the full REST depth snapshot for this symbol (limit 5000 Spot or 1000 USD-M). |
| `depth` | `payload` | JSON string containing an unwrapped diff-depth message. |
| `trade` | `payload` | JSON string containing an unwrapped Spot trade or USD-M aggregate trade message. |
| `disconnect` | | End the capture segment and record a gap. |

Place the `start` marker at or before the receipt time of the first frame in
the segment. The marker supplies a REST snapshot obtained after opening the
depth stream. Replay the buffered frames in original receipt order, including
the earliest buffered diff. Keep that diff's actual receipt time even if it
predates the REST response. The importer validates continuity at the snapshot
boundary and emits only validated top-N books. A sequence error, malformed
payload or disconnect ends the segment. Supply a fresh `start` to resume.

Trade time is the venue's execution timestamp. Aggressor side is the opposite
of the maker side. USD-M rows represent venue aggregates. Trade IDs and times
must advance in wire order (times may tie). Skipped trade IDs alone do not
establish a transport gap.

Imports are atomic and limited to 8 MiB of input, 1 MiB per payload and
256 KiB of normalized output. The archive uses its configured retention
window and per-stream payload cap.

[Spot stream format](https://developers.binance.com/en/docs/catalog/core-trading-spot-trading/api/ws-streams/~) ·
[USD-M depth synchronization](https://developers.binance.com/en/docs/products/derivatives-trading-usds-futures/websocket-market-streams/How-to-manage-a-local-order-book-correctly) ·
[USD-M aggregate trade format](https://developers.binance.com/docs/derivatives/usds-margined-futures/websocket-market-streams/Aggregate-Trade-Streams)
