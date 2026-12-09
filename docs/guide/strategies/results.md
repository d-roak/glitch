---
title: Read and compare backtests
description: Read paper equity, drawdown and fills, and compare trials under different fee assumptions.
order: 60
---

# Read and compare backtests

| Panel | How to read it |
| --- | --- |
| Summary | Net return and maximum drawdown are fractions. Trades counts completed round trips. Summary Sharpe is mean hourly simple return divided by sample standard deviation, without annualization. A zero deviation gives a dash. |
| Equity | Cash plus unrealized PnL at the candle close. The first point is initial cash and each later point is equity at the candle close after modeled costs and funding. |
| Drawdown | Equity divided by its running peak, minus one. The chart plots losses as negative values. |
| Fills | Expand to inspect individual paper transactions and recorded fees. A round trip usually has an entry and an exit fill. |
| Run log and provenance | Inspect failure details and the strategy and data hashes when recorded. |

For equity of 100, 110 and 99, the net return is −1% and the last chart drawdown is −10%. Maximum drawdown is reported as a positive 10% loss. The [radar](radar.md) uses annualized Sharpe and reports its raw value alongside its display score.

## Compare runs

Under **Dashboard backtests**, pick **Run** and **Compare with**. Result cards are shown together and the radar overlays completed trials that have radar metrics. Match the feed, window, parameters and fee before comparing a version change. Keep the **MOCK** badge and provenance in view when interpreting a result.

## Stress fees

The **2× fee return** axis deducts one additional copy of the recorded fill fees with fills, funding and sizing held fixed. For starting equity of 100, net return of −1% and recorded fees of 1, the stressed return is −2%.

To measure replay under a different fee, rerun with the alternate fee and keep the other inputs fixed. That run can change sizing and fills. Neither comparison measures execution quality in a live market.
