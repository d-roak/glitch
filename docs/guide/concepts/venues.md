---
title: Venues and quotes at size
description: Read a price for a specific side and quantity across the three venue kinds.
order: 30
---

# Venues and quotes at size

| [Venue kind](../glossary.md) | How a quote at size is formed |
| --- | --- |
| Order book (`clob`) | Walk the requested side's price levels until the quantity is covered. |
| AMM (`amm`) | Compute the amount using public pool state, the pool's pricing rules and applicable fees. |
| pAMM (`pamm`) | Use the sampled amount for the requested side and size. The mock comparison route reports unsupported sizes without interpolation. |

The current AMM and pAMM market routes use mock fixtures. A quote describes a
sample under stated costs and timing. A [paper fill](paper-live.md) requires
a separate fill model.

**Worked example (mock).** Buying 1 base unit against asks of 0.5 at 100 and
1 at 110 consumes 0.5 at each level. The average gross price is 105 quote
units, or 106.05 with a 100-basis-point fee. A request for 2 units has only
1.5 units of available depth and returns `insufficient_depth`.

See the [market data contract](../../market-data-api.md) and
[quote fixture](../../../crates/glitch-feeds/src/markets/tests.rs).
