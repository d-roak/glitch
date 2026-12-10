---
title: "Market data correctness limits"
description: "Read status and coverage signals with their limits before using the data as evidence."
order: 70
---

# Market data correctness limits

| What you see | How to read it |
| --- | --- |
| **MOCK DATA** | Synthetic observations exercise parsing, displays and accounting. |
| **Missing** or a chart gap | No eligible observation for that window. A gap does not establish zero volume. Coinbase quote minutes can be missing between polls and after restart. |
| **Stale** | An observation exists but fails the freshness rule. For Coinbase current books and latest trade pages, the cutoff is more than two minutes by source time. Candle freshness also accounts for the native interval and publication grace. |
| **Not supported** | The source or mode does not provide the requested measure. For example, pAMM fixtures provide no cumulative depth. |
| **Insufficient depth** | Visible liquidity or the supported pool window cannot price the requested size. |
| Quote failure | An exact-input simulation can revert or fail at the RPC boundary. The failed input remains visible without an output amount. |
| Old cache after a poll | Invalid or regressed Coinbase books do not replace the prior validated snapshot. Check timestamps even when values are visible. |
| High archive coverage | Many expected buckets have timestamps. Check price validation, missing events and provenance separately. |

Displayed levels can change before an order arrives. A quote, trade print
or touched price cannot establish a paper or live fill. Compare source
times, instruments and fees before interpreting a cross-venue spread.
