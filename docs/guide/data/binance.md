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
