---
title: Common research failures
description: Use recorded experiments to spot look-ahead, overfitting, optimistic costs and thin samples.
order: 6
---

| Failure | What to check | Recorded example |
| --- | --- | --- |
| Look-ahead | At the decision timestamp, every input must already be available. A signal from the bar close can first act at the next open. Confirm this in the code and then check the delayed replay. | The [initial screen](../../experiments/initial-screen.md#data-and-method) used 4,800 hourly candles per asset and entered at the next hourly open. This documents the timing rule used in the simulation. |
| Overfitting | A top-ranked result inherits the whole search. Keep the complete ledger and reserve fresh evidence before choosing a rule. | The [first replication](../../experiments/replication-001.md#positive-totals-that-still-failed) reports a top base return of 1.800% on SOL after 42 declared comparisons. Only 3 of 5 base and 2 of 5 stress blocks were positive. The rule was rejected. See the [complete ledger](../../experiments/replication-001-ledger.md). |
| Cost optimism | Verify costs before running and check what changes under the frozen stress assumptions. | In the [strategy batch ledger](../../experiments/strategy-batch-001-ledger.md#trend_8_32), the oil perpetual row with 168 trades went from 11.41% base to −13.96% stress and failed its original screen. |
| Thin samples | Read the completed-trade count and the distribution across windows alongside any win rate. | [The replication summary](../../experiments/replication-001.md#positive-totals-that-still-failed) report a 72.2% observed win rate from 18 BTC trades, below that screen's minimum of 30. Only 3 of 5 blocks were positive in each cost case. |

These are recorded paper results with study-specific rules and costs. Read the linked ledger before comparing returns or thresholds across experiments.
