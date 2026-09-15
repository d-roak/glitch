# Expanded strategy results

No strategy met the declared consistency requirements. This batch evaluated 14 fixed candidates on 10 markets: 140 full-period comparisons, each with five chronological blocks and a stressed-cost run. The eleventh intended market, S&P 500, lacked complete history and remains in the denominator.

Every result and per-market remark is in the [complete trial ledger](strategy-batch-001-ledger.md). This is exploratory research on previously inspected data. It is not a new untouched holdout, a portfolio return or a claim about future performance.

## Experiment

The window is February 27, 2026, 19:00 UTC through September 15, 2026, 19:00 UTC: 200 days of hourly candles and funding. Markets are BTC, ETH, SOL, gold, silver, crude oil, copper, the technology index, NVIDIA and Tesla. These are perpetual contracts on Hyperliquid; no shares or physical commodities are held.

Each market starts with 100 simulated USDC. Each entry uses 25% of current equity with lot rounding and a 10 USDC minimum. Signals trade at the next hourly open. The five 40-day blocks reset capital and positions but retain causal signal history. They are not statistically independent.

| Assumption | Base | Stress |
| --- | ---: | ---: |
| Native perp fee per fill | 4.5 bps | 9 bps |
| RWA perp fee per fill | 9 bps | 27 bps |
| Adverse slippage per fill | 2 bps | 10 bps |
| Funding | Approximate payments and receipts | Payments retained; receipts discarded |

These are research budgets, not reconstructed historical fees. Stress changes three assumptions together; it does not measure how much loss comes from each. Actual funding uses oracle prices, which this dataset lacks. Candle opens are an approximation. [Funding specification](https://hyperliquid.gitbook.io/hyperliquid-docs/trading/funding), [fee schedules](https://hyperliquid.gitbook.io/hyperliquid-docs/trading/fees).

The market gate requires positive returns in at least four of five blocks in both cases, positive full-period returns in both cases, no more than 5% bar-close drawdown in either case, at least 30 full-period closed positions, and base net profit factor of at least 1.2. The cross-market gate requires seven of the eleven intended markets and at least two asset classes. No gate was relaxed after viewing results.

## All attempted candidates

The original five candidates were rerun under the expanded protocol. Nine new candidates were added before evaluating returns. Positive counts below use the ten complete markets; none passed the full consistency gate on any market.

| Candidate | Rule | Positive base markets | Positive stress markets | Remark |
| --- | --- | ---: | ---: | --- |
| `trend_8_32` | 8/32-hour SMA direction | 1/10 | 0/10 | Crude oil's base gain did not survive stress. |
| `trend_16_64` | 16/64-hour SMA direction | 1/10 | 1/10 | BTC remained positive, but failed stressed drawdown and period consistency. |
| `trend_24_96` | 24/96-hour SMA direction | 1/10 | 0/10 | No positive stressed market. |
| `reversion_24_1pct` | Fade a 1% deviation from the 24-hour mean; exit at mean | 0/10 | 0/10 | Rejected throughout this universe. |
| `reversion_48_2pct` | Fade a 2% deviation from the 48-hour mean; exit at mean | 3/10 | 0/10 | High win rates did not provide a cost cushion. |
| `breakout_24_12` | Prior 24-hour channel entry, opposite 12-hour channel exit | 0/10 | 0/10 | No positive full-period market. |
| `breakout_72_24` | Prior 72-hour channel entry, opposite 24-hour channel exit | 2/10 | 0/10 | Base-only gains failed stress. |
| `breakout_168_48` | Prior 168-hour channel entry, opposite 48-hour channel exit | 5/10 | 3/10 | Broadest base coverage; stressed positives confined to crypto, with thin samples. |
| `trend_filter_24_96` | 24/96-hour SMA direction beyond 0.5% separation; otherwise flat | 2/10 | 0/10 | The fixed deadband did not produce stress-resistant gains. |
| `momentum_24_1pct` | 24-hour return beyond 1%; otherwise flat | 0/10 | 0/10 | Rejected throughout this universe. |
| `momentum_72_2pct` | 72-hour return beyond 2%; otherwise flat | 0/10 | 0/10 | Longer lookback did not repair the result. |
| `zscore_48_2` | Fade deviations beyond 2 rolling population standard deviations; exit at mean | 1/10 | 0/10 | Every market won over half its trades; nine still lost money before stress. |
| `zscore_168_2` | Same rule over 168 hours | 3/10 | 0/10 | Highest individual win rate, but none remained profitable under stress. |
| `funding_carry_24` | Oppose the sign of the last 24 observed hourly rates when mean magnitude exceeds 0.00001 | 4/10 | 0/10 | Unhedged directional exposure, not arbitrage. Combined stress removed every positive result. |

## Leads and warnings

| Candidate / market | Base return | Stress return | Net win rate | Trades | Why it is not accepted |
| --- | ---: | ---: | ---: | ---: | --- |
| 168/48 breakout / BTC | +4.04% | +2.36% | 41.67% | 24 | Too few trades and uneven blocks. |
| 168/48 breakout / ETH | +6.56% | +5.12% | 33.33% | 18 | Too few trades and uneven blocks. |
| 168/48 breakout / SOL | +6.77% | +5.06% | 42.11% | 19 | Too few trades, uneven blocks and drawdown above 5%. |
| 16/64 trend / BTC | +8.19% | +2.47% | 41.25% | 80 | Only three positive stress blocks; stressed drawdown 5.41%. |
| 168-hour z-score / ETH | +1.14% | -1.33% | 78.79% | 33 | 11.21% base drawdown; net profit factor only 1.07. |
| 48-hour z-score / silver | +4.50% | -10.62% | 73.73% | 118 | 8.25% base drawdown and losses under stress. |
| 8/32 trend / crude oil | +11.41% | -13.96% | 35.12% | 168 | 9.72% base drawdown; earlier promising holdout did not establish consistency. |

The weekly breakout is a hypothesis worth observing on new data, with its parameters unchanged. Its three stressed-positive markets are correlated crypto assets. That does not establish broad applicability to stocks or commodities.

The mean-reversion results are a warning against optimizing win rate. Small frequent wins can be outweighed by larger losses. The ledger reports average wins and losses, expectancy, worst trade and losing streaks so the failure is visible.

## Reproduce

```sh
uv run glitch research-batch --output reports/strategy-batch-001-reproduction
```

Preserve the saved datasets. The command does not fetch replacement data, read wallet configuration or submit orders. Existing output directories are rejected. The [declaration snapshot](strategy-batch-001-declaration.json) records code and data hashes; local reports contain all trade-level net P&Ls and block statistics. Reproduction checks accounting only and is not another independent success or failure.

## Next evidence

Do not search these same candles indefinitely for a passing parameter combination. Collect future observations for frozen candidates and record bid/ask depth, oracle prices and RWA session transitions. The current hourly dataset cannot test order-book strategies, maker execution, partial fills or gap liquidity. The batch has not established a consistently profitable strategy; the remaining work requires better data and prospective evidence.
