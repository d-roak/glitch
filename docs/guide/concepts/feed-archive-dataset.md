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
60-minute intervals. Its mock replay archive holds 48 hourly candles from
February 27, 2026 at 00:00 UTC through March 1 at 00:00 UTC, end exclusive.
Selecting the first 24 hours of that dataset gives 24 inputs. A gap in a
requested hourly archive window blocks replay.

See the [backtest archive implementation](../../../crates/glitch-feeds/src/backtests/archives.rs)
and [archive reference](../../data-feeds.md).
