---
title: "Order-book venues"
description: "Read displayed liquidity, the midpoint, and size-specific quotes on order-book venues."
order: 100
---

# Order-book venues

An order book shows bids to buy and asks to sell. The midpoint averages
the best bid and ask. Cumulative size sums displayed base quantity from
the best price outwards on each side.

A modeled buy walks asks from the lowest price. A modeled sell walks bids
from the highest. The quote uses the volume-weighted average price and
then applies the assumed taker fee. Insufficient displayed size leaves
that side unpriced. Depth shows displayed size before fees.

In mock Markets, BTC-USD includes [Hyperliquid](hyperliquid.md),
[Binance](binance.md), and [Coinbase](coinbase.md). The real-mode quote
source is opt-in Coinbase BTC-USD. [Polymarket](polymarket.md) uses binary
outcome books in separate research inputs.
