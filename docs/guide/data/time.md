---
title: "Market data clocks"
description: "Distinguish source, sample, and receipt times before measuring freshness or replaying an observation."
order: 60
---

# Market data clocks

Times in the market API are UTC Unix milliseconds. Check the time basis
alongside the value.

| Clock | Interpretation |
| --- | --- |
| Venue event time | The venue timestamp on a book or trade when supplied. |
| Candle boundary | UTC bucket start and end. Live Coinbase candle source time is bucket end. Synthetic trade-derived candle source time is the last included trade. |
| Block time | Header timestamp for pinned EVM quotes and logs. Multiple events share it. The block hash identifies the sampled state, and log index orders swaps within that block. |
| Receipt time | Collector wall clock when data arrived. Coinbase product stats use it as their source time because that payload has no venue timestamp. |
| Sample time | Placement on a quote history chart. Live Coinbase uses actual book receipt time. Mock quote histories use synthetic samples. |
| Monotonic elapsed time | Request duration measured without wall-clock adjustments. It is an interval, with no UTC timestamp. |

For a causal replay, use recorded publication or receipt evidence to
decide when an observation was available. A block timestamp or candle
close describes the source event. It does not show when the collector
could act on it.

[Feeds and ingest latency](feeds.md) · [Archived series availability](../../archived-series.md)
