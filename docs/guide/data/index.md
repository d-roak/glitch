---
title: "Market data"
description: "Find public market observations and archived inputs for glitch research."
order: 10
---

# Market data

glitch uses public observations for research and paper simulation. Live trading
eligibility is false. Market data covers crypto and includes archived RWA
perpetuals on crypto venues.

| I want to | Read |
| --- | --- |
| Understand which paths update and what survives a restart | [Feeds](feeds.md) |
| Check a month for history and gaps | [Backfill and coverage](archive.md) |
| See what Add feed can collect | [Connectors](connectors.md) |
| Read charts, trades, quotes, and depth | [Markets](markets.md) |
| Interpret timestamps, stale data, and missing evidence | [Clocks](time.md), [Correctness limits](correctness.md) |
| Review source terms or extend data coverage | [Source terms](terms.md), [Add a connector or venue](adding-a-connector.md) |

| Venue kind | Supported families and research inputs |
| --- | --- |
| [Order book](order-books.md) | [Hyperliquid](hyperliquid.md), [Coinbase](coinbase.md), [Binance](binance.md). [Polymarket](polymarket.md) uses a separate research archive. |
| [Public AMM](amm.md) | [Constant product](constant-product.md), [Concentrated liquidity](concentrated-liquidity.md), [Solana pool observations](solana.md) |
| [Proprietary AMM](pamm.md) | [Configured EVM quoters](evm-quoters.md) |
