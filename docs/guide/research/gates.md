---
title: Paper validation gates
description: Read the eight checks, their thresholds, and the limitations of a passing verdict.
order: 2
---

These checks apply to the [current Lab gate](../../../crates/glitch-lab/README.md#paper-validation-gates). Archived experiments keep their original thresholds. The gate uses one unit of exposure per signal and a fixed capital denominator. A signal at the bar close enters at the next open and exits one open later. Replay checks the archived trades against opens, fees and slippage.

| Gate | Required result | Why |
| --- | --- | --- |
| One-bar delay | Shift signals one more bar and pass the six checks from sample size through deflated Sharpe below. | Test sensitivity to acting later. Signal generation still needs a causal review. |
| Sample size | At least 100 completed round trips in development. | Prevent a handful of trades from advancing. |
| Costs | Development net return strictly above zero at twice the declared fees and slippage. | Test the effect of worse simulated execution costs. |
| Unseen data | Per-bar Sharpe of at least 0.5 on the final 30% of bars, rounded up. | Evaluate the frozen rule on a separate chronological window. |
| Walk-forward | Strictly positive net returns in at least five of six development test windows. | Check that the outcome extends across time. |
| Significance | Development t-statistic strictly above 3. | Screen for a mean return large relative to its estimated noise. |
| Deflated Sharpe | Development deflated Sharpe of at least 0.95 using the shared ledger count. | Raise the benchmark for a strategy selected from many attempts. |
| Baseline ladder | Total net P&L across the six development test windows exceeds the best single baseline's total by more than the frozen nonnegative margin. | Require improvement over simple rules under the same windows and costs. |

The ladder contains always-long, 2/8 and 4/16 moving averages, four-bar momentum, eight-bar mean reversion and breakout, and fixed-seed random direction. The delayed replay excludes the ladder. Sharpe and t-statistic inputs include flat periods. The t-statistic and the deflation benchmark use independent, identically distributed (IID) reference assumptions, which serially dependent returns may violate.

The gate supports fixed-size, one-bar trades with explicit fees and slippage. If funding, multi-bar inventory, variable sizing or venue-specific fills are material, record the unsupported mechanics and block approval. A `PASS` is a paper validation result. `FAIL` and `CONTAMINATED` are recorded verdicts and can return a successful process exit. Read the verdict and reasons before advancing.
