---
title: Fees and cost stress
description: See how the Lab gate recomputes a paper result at doubled modeled costs.
order: 100
---

# Fees and cost stress

A [fee](../glossary.md) is a transaction charge. [Slippage](../glossary.md)
models a worse execution price. A quote can already include a fee, so check the
cost basis before applying costs again.

The Lab gate's [cost stress](../glossary.md) uses the replay's fees and slippage.
It deducts their sum a second time and requires positive development net return
at doubled costs. Funding or other costs required by a strategy must remain
explicit. If the gate cannot model them, approval is blocked.

**Worked example (illustrative, one unit).** A modeled long from 100 to 103
has a gross result of 3 quote units. A fee of 1 and slippage of 1 leave a net
result of 1. Doubling the costs leaves −1, so a development sample consisting
of only this trade would fail the cost check.

See the [gate accounting](../../../crates/glitch-lab/src/gate.rs)
and [supported accounting rules](../../research-loop.md#nightly-declaration-and-budget).
