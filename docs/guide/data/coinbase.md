---
title: "Coinbase Exchange data"
description: "Distinguish spot backfills from opt-in BTC-USD market observations."
order: 120
---

# Coinbase Exchange data

**Archive.** Built-in and managed feeds support 1m and 1h candles for
BTC-USD and ETH-USD. Managed start dates begin at 2020-01-01. Sync
collects eligible completed UTC days within the selected month.

**Markets.** In real mode, an explicit `GLITCH_MARKET_COINBASE_TAKER_BPS`
from 0 to 1,000 enables spot polling. Set `GLITCH_MARKET_SPOT_PAIRS` to a
comma-separated selection of BTC-USD, ETH-USD and SOL-USD. The default is
BTC-USD. Each pair has a separate cache with at most 100 aggregated book
levels per side and a latest page of up to 50 trades.
It converts the reported maker side to aggressor side. The stats poll
provides 24h base volume. Candle history uses completed five-minute source
candles and aggregates them for the larger intervals.

HTTP 429, 451, 401 and 403 stop polling until restart. A restart clears
the Markets cache. `serve` refuses to start when a polled pair is also a
recorded pair from `--live-sources`, because one source would hide the
other. Market views also work with synthetic data in mock mode.

[Backfill and source details](../../data-feeds/coinbase.md) · [Market polling details](../../market-data-api.md#opt-in-live-spot-markets)
