---
title: Point-in-time data and look-ahead
description: Use availability times to decide which records a strategy can see.
order: 70
---

# Point-in-time data and look-ahead

[Point-in-time data](../glossary.md) reflects what a strategy could know at
the decision time. The engine's view tracks source time, receipt time when
known, and availability time. A candle's source time is its close.
Using its close before availability introduces [look-ahead](../glossary.md).

**Worked example (mock).** At decision time 100 ms, a candle closed and
available at 90 ms is visible. A candle closed at 100 ms and available at
101 ms is hidden. Sorting by candle close alone would expose it 1 ms early.

See the [point-in-time view fixture](../../../python/src/glitch/lab/pit_test.py).
