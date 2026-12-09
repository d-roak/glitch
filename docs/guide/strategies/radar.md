---
title: Radar metrics
description: Look up each radar axis, its scaling and when it is missing.
order: 70
---

# Radar metrics

Let `E₀` be initial equity, `Eₙ` final equity, `n` the number of hourly returns, and `r` the hourly simple returns `Eᵢ / Eᵢ₋₁ − 1`. The mean and sample standard deviation below use those returns. Completed round-trip net PnL includes entry and exit costs and funding charged to the trade.

| Axis | Raw calculation | Additional undefined cases | Score bounds |
| --- | --- | --- | --- |
| Net return | `Eₙ / E₀ − 1` | — | −25% to 25% |
| Max drawdown | Largest `1 − equity / running peak`, including initial equity | — | 0% to 30%, inverted |
| Sharpe | Mean return × √8760 / sample standard deviation | Fewer than two returns or zero variance | −1 to 3 |
| Sortino | Mean return × √8760 / √mean(min(return, 0)²), averaging over all hours | Fewer than two returns or no negative returns | −1 to 4 |
| Calmar | `((Eₙ / E₀)^(8760 / n) − 1) / max drawdown` | Fewer than two returns or zero drawdown | −1 to 3 |
| Win rate | Strictly profitable round trips / completed round trips, including breakeven trips in the count | No completed trips or incomplete or nonfinite net PnL | 0% to 100% |
| Profit factor | Sum of winning net PnL / absolute sum of losing net PnL | No completed trips, incomplete or nonfinite net PnL, or no losing trips | 0 to 3 |
| 2× fee return | Net return − recorded fill fees / `E₀` | Missing, negative or nonfinite fill fees | −25% to 25% |

All equity-based axes require at least two consecutive hourly equity points with positive, finite values. Any nonfinite result is missing. Raw percentage values are fractions in the API.

Scores interpolate linearly from 0 to 1 across the fixed bounds and clip at the endpoints. The drawdown score runs from 1 down to 0 as drawdown rises. Missing values have a reason and no score, leaving a gap in the trace. Older results may lack the radar entirely. Read the raw values for differences outside the bounds. Annualization over a short paper run can produce extreme ratios.
