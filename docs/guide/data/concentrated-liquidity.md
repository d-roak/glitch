---
title: "Concentrated-liquidity pools"
description: "Read quotes that cross price boundaries and distinguish them from daily candle fixtures."
order: 170
---

# Concentrated-liquidity pools

Liquidity is active over specified price ranges. A quote starts with the
current price and active liquidity, then updates liquidity at initialized
ticks as it crosses them. Per-step input and fees round up, and output
rounds down.

In mock **ETH-USDC**, `mock-v3` decodes a pool state fixture with one
bitmap word and initialized ticks. Its depth shows cumulative WETH at
supported boundaries before fees. A quote that needs liquidity outside
the supported window can report insufficient depth. The fixture has no
gas or transfer-tax estimate.

The managed **Uniswap v3** connector is a separate mock daily candle
backfill. It parses a subgraph-shaped response for a pool address.

[Public AMM route details](../../market-data-api.md#mock-public-amms)
