---
title: "Hyperliquid data"
description: "Find crypto and RWA perpetual archives, mock Markets data, and bounded public collectors."
order: 110
---

# Hyperliquid data

Markets shows a synthetic BTC perpetual book, trades, candles and
perpetual statistics in mock mode. Registry-backed RWA entries such as
gold and silver expose Archive links. Historical crypto and RWA candles
are declared in the [seed registry](../../../config/data-feeds.toml).

**Add feed** provides mock perpetual candles and hourly funding for the
declared symbol list. Only the candle connector offers mock keep-fresh.

The separate [public history collector](../../data-feeds/hyperliquid.md)
reads closed candles and hourly funding. The candle endpoint serves a
rolling 5,000-candle window. The collector records the older requested
prefix as retention-limited. [Tick recordings](../../ticks.md) have their
own coverage and gap evidence.

## Import captured public frames

`glitch-feeds recordings-import config/live-sources.toml ARCHIVE_ROOT hyperliquid BTC --hyperliquid-wire`
reads bounded NDJSON from standard input. Each line contains
`received_ms` (the UTC Unix millisecond receipt time recorded by the
capture process) and `frame` (the original WebSocket JSON object).
Use one configured instrument per import. Crypto perps and the configured
gold and silver RWA perps use their exact venue symbols. The import
works with collection disabled and makes no network requests.

Every `l2Book` frame replaces the previous aggregate snapshot. The
import checks both sides before retaining the configured depth.
The venue supplies no sequence or checksum for this snapshot channel.
Public trades retain their aggressor side, exact price and size, and
venue timestamp. Perpetual `activeAssetCtx` records carry mark and
signed funding as decimals with receipt time as their clock. Subscription
acknowledgements and pongs produce no observations.

Malformed frames, wrong instruments, invalid decimals, crossed books,
and backwards archive timestamps reject the batch. A capture process
can use the normalized importer to archive an explicit gap before
importing a new batch after a disconnect. Live connection, automatic gap
handling, spot markets and Lighter are outside this import path.

See the [public collector reference](../../data-feeds/hyperliquid.md#websocket-frame-reference)
for the venue message definitions.
