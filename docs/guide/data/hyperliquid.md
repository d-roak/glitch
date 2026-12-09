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
