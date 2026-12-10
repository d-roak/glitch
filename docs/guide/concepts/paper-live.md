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

## Mock BTC exit boundary

The Rust `glitch-exec-hl` library can exercise one native BTC testnet
reduce-only IOC exit with an injected mock. It requires a fresh, account-bound
default-venue snapshot with no open orders. The exit must oppose the BTC
position and may close at most its current size. The mock uses fixed BTC asset
and precision metadata. The adapter checks integer ticks and lots, then
round-trips the decimal wire strings before committing the intent.

The dispatch callback runs once after the journal commits the pending intent.
Timeouts and malformed responses leave an unknown outcome. Acknowledged fills
remain accepted until reconciled. The same client ID is never sent again, and
an unresolved intent blocks other attempts. A mock lookup supplies order
evidence by client ID, and the journal compares it with the original intent.
A missing lookup leaves the uncertainty intact.

This library path uses no network, signing or credentials by itself and has
no operator CLI. Live metadata and account validation, signed submission,
venue response verification for reconciliation, entries and native bracket
protection require further work.
