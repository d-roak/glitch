---
title: "Read Markets"
description: "Interpret venue charts and compare size-specific quotes and depth."
order: 50
---

# Read Markets

Choose a pair, then open a venue or its comparison. Check **MOCK DATA**
and the instrument type before comparing spot and perpetual prices.
Registry-backed Hyperliquid RWA entries link to Archive datasets.

In live spot mode, if a candle request fails or omits the latest completed
five-minute bucket, the worker can try again on the next scheduled poll.
Previously observed buckets stay visible within the retention window.

| View | What it shows |
| --- | --- |
| Candles | Open, high, low, close and volume on completed UTC buckets. Choose 5m, 15m, 1h or 4h. Missing Coinbase input intervals leave gaps in aggregates. |
| Order book | Displayed bids and asks, size and cumulative size in base units. **Price grouping** combines levels for display. |
| Trades | Recent observed trades with source time, aggressor side, price and size. Coinbase polls a latest page and can miss prints between polls. |
| Quote ladder | Average pool swap prices at specific sizes. Inspect the base size, side, source time and fee label. A pAMM exact-input buy and sell can land at different base sizes. |
| Comparison | Select **Quote size** and **Quote window**. The ranking uses current, complete, fee-adjusted two-sided quotes at that base size, sorted by spread relative to the reference midpoint. |
| Depth | Cumulative base size against signed price offset from the reference midpoint. Order-book depth uses displayed levels before fees. Public pool depth uses marginal prices before fees. pAMM depth is unavailable. |

In the mock BTC-USD comparison, the Coinbase book supplies the reference
midpoint and one USDC is valued at one USD. Default taker assumptions are
4.5 bps for Hyperliquid, 10 bps for Binance and 60 bps for Coinbase. Real
Coinbase uses the configured research fee. Pool quotes can already include
pool fees. Read the fee label before comparing them. Gas is excluded from
the mock pool comparison.

**Synthetic calculation.** At a base size of 1, a model consumes 0.5 units at each of two levels
priced at 100 and 110 for an average gross price of 105. With a 100 bps
quote-currency taker fee, the buy costs 106.05 per unit and the sell
receives 103.95 per unit when the two sides are evaluated separately at
those same levels. A size of 2 exceeds the displayed size, so the model
reports insufficient depth with 1.5 units available. This example checks quote arithmetic.

## Recorded live markets

In real mode, every venue streamed with `--live-sources` (see
[Stream live market data](feeds.md#stream-live-market-data)) appears in
Markets. Instruments are grouped by base asset into one USD pair, for
example BTC-USD, with one order-book venue per recorded instrument. A venue
that records one instrument for the base keeps its name. Otherwise the ID adds
the native quote or the instrument type, such as `binance-usdc` (spot USDC)
and `binance-usdt` (USD-M perpetual), or `bitget-spot` and `bitget-perp`.
USDC and USDT prices are shown as recorded, without conversion to USD.
Recorded Hyperliquid RWA perpetuals join the registry-backed RWA pair of the
same instrument. The dashboard shows that venue's Archive datasets.

| View | Recorded source |
| --- | --- |
| Order book | Newest recorded book snapshot, up to the configured depth. |
| Trades | Newest 50 recorded prints. Prints without an aggressor side are counted in `omitted_unknown_side` and left out. |
| Candles | OHLC and base volume from recorded trades. A bucket appears only when the stream recorded all of it. A gap, the start of the archive or a bucket the stream has not passed yet leaves it missing. |
| Stats | Mark and hourly funding from Hyperliquid asset context records. Other fields are not supported. 24h volume stays missing unless the archive covers the whole 24 hours. |
| Comparison and depth | Each venue's newest book at every sampled minute. The reference midpoint is the first USD spot venue (Coinbase), otherwise the first USD venue. Quotes use book prices before fees, because no fee is configured for recorded venues. |

A book, trade list, candle series or stat is **stale** when its newest
record is older than two minutes or the stream's newest record is a gap.
A book is also stale once any gap follows it.
Stale and missing samples never rank. The per-stream payload limit
(`payload_bytes_per_stream`) bounds history. Busy book streams can keep only
minutes of records, so their candles stay missing.

[Market data API](../../market-data-api.md) · [Correctness limits](correctness.md)

## Captured pool reserves

When the operator loads an Ethereum WETH/USDC reserve capture, choose
**ETH-USDC → Captured WETH/USDC pool** for the block, reserves and quote
ladder. The pair view shows the captured quote window and depth at the
newest block. Missing minutes appear as gaps. Old blocks remain visible
with a stale label and have no current rank. If the operator loads a second
pool in the capture, toggle either pool in the comparison. Quotes use a
common time window, and the ranking requires fresh quotes from the same
block. Depth uses each pool's own block and the displayed common reference.
When sampled swap logs are included, open **Trades** to
see the most recent usable swaps with their block times, sides, prices and
sizes. Sampled blocks can leave gaps in the trade history.
When the capture also contains consecutive, hash-linked blocks and complete
swap logs, the candle chart shows OHLC and WETH volume for fully covered UTC
buckets with trades. Missing blocks, unknown logs or undecodable swaps leave
the affected bucket empty. The candle's source time is the last swap's
block time.
The **24h volume** card shows total WETH exchanged in the 24 hours ending
at the latest captured block when every block in the window is linked and
has complete usable swap logs. An empty but fully covered window shows zero.
Partial coverage shows **Missing**. The card ages with the ending block time.

To collect a batch from a public Ethereum RPC, use
`glitch-feeds evm-amm-capture` with an operator-configured allowlist and
1–16 consecutive block heights. Add `--secondary` to collect both pools
at the same blocks. Load a successful capture into the feeds archive and
restart feeds to see it in Markets. If the operator enables
`GLITCH_MARKET_REPLAY_RELOAD=true`, atomically replacing the capture updates
Markets within the next polling cycle and dashboard refresh. Invalid or
missing replacements leave the last accepted capture in place, where it
continues to age. A single batch can populate quotes,
depth and recent trades. For candles and 24-hour volume, gather
consecutive batches and combine them offline with
`glitch-feeds evm-amm-assemble` before loading the replay. Conflicting
block evidence fails assembly and missing blocks stay visible as gaps.

[Collector setup](../../market-data-api.md#collecting-a-bounded-pool-capture) · [Capture configuration](../../market-data-api.md#captured-eth-usdc-pool)
