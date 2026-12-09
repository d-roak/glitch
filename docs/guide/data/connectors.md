---
title: "Connectors"
description: "See which datasets the Add feed catalog can create and which connectors use fixtures."
order: 40
---

# Connectors

Use **Add feed** for managed backfills. The catalog describes supported
instruments, intervals and start bounds. Real mode hides mock-only
connectors. The managed registry holds up to 16 active feeds.

| Connector | Data | Mode |
| --- | --- | --- |
| [Coinbase Exchange](coinbase.md) | BTC-USD and ETH-USD spot candles at 1m or 1h | Real and mock |
| [Binance Spot](binance.md) | Bulk spot trade candles | Real and mock |
| [Binance USD-M trade candles](binance.md) | Bulk BTCUSDT, ETHUSDT and SOLUSDT futures trade candles | Real and mock |
| [Binance USD-M mark-price candles](binance.md) | Mark-price bars for those futures symbols | Real and mock |
| [Binance USD-M funding](binance.md) | Monthly funding units for those futures symbols | Real and mock |
| [Hyperliquid perpetual candles](hyperliquid.md) | Declared crypto and RWA symbols, 1m through 1d at supported intervals | Mock |
| [Hyperliquid perpetual funding](hyperliquid.md) | Hourly funding for declared symbols | Mock |
| [Uniswap v3](concentrated-liquidity.md) | Daily pool candles in a subgraph response format | Mock |
| Generic REST candles | 1h or 1d candles using configured response-field mappings | Mock |

Market quote routes, the EVM sampler, and standalone collectors have
separate interfaces. See [Feeds](feeds.md) for how data reaches each view
and [Source terms](terms.md) before creating a Binance feed.
