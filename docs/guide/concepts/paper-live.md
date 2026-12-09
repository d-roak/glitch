---
title: Paper, live, and live eligibility
description: Understand what a simulated result authorizes in the research workflow.
order: 80
---

# Paper, live, and live eligibility

| [Term](../glossary.md) | Meaning for a run |
| --- | --- |
| Paper | Fills and positions are simulated. Paper-forward uses observations collected under a frozen plan and requires owner promotion. |
| Live | Orders use real capital. The research workflow ends at paper. |
| Live eligibility | Research outputs report `live_eligible: false`, including completed replays. |

**Worked example (mock).** Trial 1 in the hourly lifecycle fixture completes
with `state: done` and `live_eligible: false`. It has finished its paper
replay and sent 0 real orders. Completion gives no authorization to trade.

See [promotion and halt](../../research-loop.md#human-promotion-and-halt)
and the [backtest lifecycle fixture](../../../crates/glitch-feeds/src/backtests.rs).
