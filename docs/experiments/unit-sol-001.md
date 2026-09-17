# SOL carry result

SOL/USOL failed the unchanged carry screen. Base return was 0.0593% over 200 days; stressed return was -0.0905%. All 5 stressed 40-day blocks lost money. This adds one failed comparison after the HYPE, BTC and ETH failures.

The window is February 27, 2026 19:00 UTC through September 15, 2026 19:00 UTC. Exit is at September 15 18:00 UTC, the final covered open after its funding settlement. Collection used 1 paced spot-history request and cached perpetual funding/metadata. No rate limit, retry, wallet access or order occurred. Exact offline replay passed.

## Account results

Both simulations start with 100 USDC, hold 0.30 USOL long against 0.30 SOL short, and cap initial spot expenditure at 25 USDC. Remaining cash independently collateralizes the short. Drawdowns below are loss magnitudes.

| Measure | Base | Stress |
| --- | ---: | ---: |
| Final equity, USDC | 100.0593 | 99.9095 |
| Net return | 0.0593% | -0.0905% |
| Maximum sampled drawdown | 0.3689% | 0.4237% |
| Net funding receipts, USDC | 0.1839 | 0.1839 |
| Price P&L including slippage, USDC | -0.0620 | -0.1491 |
| Explicit fees, USDC | 0.0626 | 0.1253 |
| Minimum separate margin buffer, USDC | 63.4386 | 63.3714 |

The [unchanged protocol](../unit-carry.md) uses 7/4.5 bps spot/perpetual fees and 2 bps slippage at base, versus 14/9 bps fees and 10 bps slippage under stress. Signed funding is included in both. The separate diagnostic that discards positive funding receipts returned -0.6848%; retained funding debits were 0.5602 USDC.

## Independent chronological blocks

Each block restarts with 100 USDC, resets quantity and pays all four fills. Boundaries below are at 19:00 UTC; exit is 1 hour before the exclusive end. Block returns are not additive to the full-period hold.

| Block and 2026 window | Base return | Stress return |
| --- | ---: | ---: |
| 1: February 27–April 8 | -0.3386% | -0.4750% |
| 2: April 8–May 18 | -0.0498% | -0.1878% |
| 3: May 18–June 27 | -0.1062% | -0.2303% |
| 4: June 27–August 6 | 0.0963% | -0.0393% |
| 5: August 6–September 15 | 0.1377% | -0.0239% |

## Remarks

- The full-period base profit was about 0.06 USDC. It disappeared under the predeclared cost stress. A positive headline return would conceal that fragility.
- The nominal hedge uses [Unit's verified USOL identity](https://docs.hyperunit.xyz/developers/key-addresses/mainnet/token-metadata), token 254 and USDC market `@156`. Wrapper custody, redemption and depegging risk remain.
- This fixed-hold adaptation of [published funding carry](https://docs.neutral.trade/for-capital-allocators/market-neutral/hyperliquid-funding-arb) omits automatic rebalancing, undisclosed entry/exit criteria and the provider's HLP allocation. It does not replicate the full provider portfolio.
- Asset selection followed the earlier carry failures. This is adaptive research on inspected history, not fresh validation. No parameters or acceptance thresholds changed.
- Fee-token inventory, historical oracle prices, dust, executable depth and simultaneous two-leg fills remain model limitations. Separate-margin checking is a proxy, not the exchange liquidation model.

[Compact results](unit-sol-001-results.json) retain all fields except equity arrays. [Provenance](unit-sol-001-provenance.json) retains declarations and data hashes; complete local artifacts are in `reports/unit-sol-001/`. All live-eligibility and demonstrated-consistency flags are false.
