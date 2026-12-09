---
title: Feed, archive, and dataset
description: Follow a feed declaration through archived records to the input selected for a run.
order: 10
---

# Feed, archive, and dataset

| [Term](../glossary.md) | What to identify |
| --- | --- |
| Feed | Source, instrument, record type and interval. |
| Archive | Stored records, provenance and observed coverage. |
| Dataset | The named collection a consumer selects. A backtest also fixes a time window and hashes the replay input. |

**Worked example (mock).** The `hl-btc-1h` feed specifies BTC candles at
60-minute intervals. In the archive fixture, a March 2026 backfill publishes
hourly records. The backtest catalog selects a 48-hour window from available
coverage, and replay loads 48 candles from the named dataset. A requested
window that crosses an archive gap fails.

See the [backtest archive implementation](../../../crates/glitch-feeds/src/backtests/archives.rs)
and [archive reference](../../data-feeds.md).
