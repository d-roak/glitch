# First HYPE carry result

The fixed HYPE spot-long/perpetual-short study made money over its historical window but failed its declared acceptance rule. All 5 base-cost blocks were positive; only 4 stressed blocks were positive. No thresholds were changed after observing that result.

The data covers February 28, 2026 00:00 UTC through September 16, 2026 00:00 UTC. Modeled exit is at the final covered open, September 15 at 23:00 UTC. Collection used 15 paced public requests with no rate-limit response. Exact offline replay passed. No wallet was read and no orders were placed.

## Account results

| Measure | Base costs | Stress costs |
| --- | ---: | ---: |
| Starting simulated capital | 100 USDC | 100 USDC |
| Final equity | 102.4394 USDC | 102.1790 USDC |
| Net return | 2.4394% | 2.1790% |
| Maximum sampled drawdown | 0.2389% | 0.3584% |
| Net funding receipts | 2.6207 USDC | 2.6207 USDC |
| Spot/perpetual price P&L, including slippage | -0.0725 USDC | -0.2240 USDC |
| Explicit trading fees | 0.1089 USDC | 0.2178 USDC |
| Minimum separate perpetual margin buffer | 12.7556 USDC | 12.6872 USDC |

Both versions held 0.91 HYPE on each leg. Spot entry expenditure was capped at 25 USDC, with remaining cash backing the short. The short's notional grew as HYPE rose; this was fixed quantity, not continuously maintained 25% exposure.

## Chronological blocks

Each block independently starts with 100 USDC and pays all four fills. These are separate comparisons, not a combined portfolio or a compounded return sequence.

| 40-day block | Base return | Stress return |
| --- | ---: | ---: |
| 1 | 0.1667% | 0.0014% |
| 2 | 0.0719% | -0.0793% |
| 3 | 0.3695% | 0.2117% |
| 4 | 0.2094% | 0.0799% |
| 5 | 0.2657% | 0.1048% |

Block 2 failed the all-five-positive stress rule. Block 1's stressed profit was about 0.0014 USDC, too small to interpret as a dependable cushion against unmodeled costs. The full-period hold trades less often than five separately opened and closed blocks; quantities also differ because each block restarts its allocation.

## Remarks

- Removing positive funding receipts changed the base-cost return to -0.5058%. Funding supplies the return; the hedge alone does not create profit.
- The separate margin buffer shrank despite positive combined equity. Matching quantities does not remove short-leg collateral risk. Spot gains were never transferred into the perpetual margin account.
- This is a parameter-free mechanism test inspired by [Noon's public assessment](https://forum.noon.capital/t/risk-assessment-basis-trading/101), not its private execution strategy. One 200-day held position does not establish a repeatable trade win rate.
- Actual spot fee tokens, received inventory, dust and historical oracle prices remain accounting limitations. Both legs' assumed fees and slippage are included, but actual executable costs are unverified. See the complete [protocol and limitations](../carry.md).
- The BTC/ETH extension in issue 27 is adaptive historical research prompted by this result. HYPE remains rejected; it will not disappear from the denominator if another market looks better.

The [compact results](carry-001-results.json) retain all account and block statistics except the equity arrays. [Provenance](carry-001-provenance.json) records declarations and input hashes. Complete local results, including equity arrays, remain under `reports/carry-001/`. `live_eligible`, `consistent_return_demonstrated` and `existing_strategy_gate_passed` are all false.
