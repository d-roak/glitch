---
title: Backtests and trials
description: Keep the full count of attempts when interpreting a backtest result.
order: 50
---

# Backtests and trials

A [backtest](../glossary.md) replays a strategy against a historical input
window using modeled fills and costs. A [trial](../glossary.md) is the
attempt record. [N](../glossary.md) counts distinct attempts across the
research record, including dead ends that never reach the runner. Keeping the
failures visible shows how much search preceded a result.

**Worked example (mock).** The hourly lifecycle fixture records 1 completed,
1 failed and 2 cancelled trials. Their trial numbers are 1 through 4. For
this set of attempts, N is 4 even though only one produced a result. Trial
count and trade count measure different things.

See the [journal counting rules](../../research-loop.md#journal-freeze-and-gate).
