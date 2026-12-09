---
title: "Constant-product pools"
description: "Read reserve-based quotes and pre-fee depth for the mock constant-product pool."
order: 160
---

# Constant-product pools

The pricing rule keeps the product of the two reserves constant before
fees and integer rounding. The reserve ratio gives the pre-fee midpoint.
As a swap changes reserves, its average price depends on size.

In mock **ETH-USDC**, `mock-amm` decodes a two-reserve response from a
synthetic block fixture. It prices an exact base amount sold or bought
with a 30 bps input fee. Exact-input output rounds down in atomic units.
Exact-output input uses integer division and adds one atomic unit.

Depth samples the pre-fee marginal curve at 0.01, 0.1, 1, 10 and 100 WETH.
This pool fixture supplies a quote ladder and depth. Its candles, trades
and stats are unavailable.

[Public AMM route details](../../market-data-api.md#mock-public-amms)
