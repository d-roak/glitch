---
title: "Proprietary automated market makers"
description: "Understand sampled quotes from pools whose public interface does not expose a depth curve."
order: 180
---

# Proprietary automated market makers

A proprietary automated market maker (pAMM) can be observed through a
quote interface at specified inputs. Each result describes one side,
input, output and sampled state. Report quote failures at their original
sizes. A ladder of sampled results gives no continuous depth curve.

Mock **ETH-USDC** has two pAMM venues. Their venue ladders use one-block
exact-input results. Their comparison histories use separate synthetic
bid and ask fixtures at matched base sizes. The comparison omits
unsupported sizes and excludes gas. One venue also exposes synthetic swap
logs from the observed block. Candles, stats and cumulative depth are
unavailable.

[Configured EVM quoters](evm-quoters.md) · [Mock market details](../../market-data-api.md#mock-pamm-venues)
