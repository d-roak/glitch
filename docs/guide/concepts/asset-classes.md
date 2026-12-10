---
title: Asset classes
description: Distinguish crypto from real-world asset references in market data.
order: 90
---

# Asset classes

glitch is crypto-first. [RWA](../glossary.md) market data covers
real-world references on crypto venues. News and company profiles cover crypto.

**Worked example (configured feeds).** Two declarations both use a 60-minute
candle interval. The BTC perpetual feed `hl-btc-1h` is crypto. The
gold-referenced perpetual feed `hl-xyz-gold-1h` is RWA. The RWA classification
describes the underlying reference. The candles describe the perpetual market.

See the [feed declarations](../../../config/data-feeds.toml).
