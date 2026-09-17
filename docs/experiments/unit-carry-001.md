# BTC and ETH carry results

Both fixed spot-long/perpetual-short studies earned positive full-period returns but failed the unchanged carry acceptance rule. BTC/UBTC and ETH/UETH each lost money in 3 of 5 stressed blocks. Neither is a historical carry lead, and no acceptance threshold was relaxed.

The shared window covers February 27, 2026 19:00 UTC through September 15, 2026 19:00 UTC. Modeled exit is September 15 at 18:00 UTC, the last covered candle open. This 200-day window starts and ends 5 hours earlier than the [HYPE study](carry-001.md), because it reuses the original BTC/ETH perpetual caches.

Collection required 2 paced public requests, one spot candle window per market. There were no retries, rate-limit responses, funding downloads or wallet reads. Both collections succeeded and exact offline replay passed. No orders were placed.

## Account results

Each market starts with its own simulated 100 USDC. These results are separate accounts, not gains in the user's wallet or a combined portfolio. Drawdowns below are shown as loss magnitudes.

| Measure | BTC base | BTC stress | ETH base | ETH stress |
| --- | ---: | ---: | ---: | ---: |
| Final equity, USDC | 100.5695 | 100.4209 | 100.7210 | 100.5652 |
| Net return | 0.5695% | 0.4209% | 0.7210% | 0.5652% |
| Maximum sampled drawdown | 0.2597% | 0.2599% | 0.1432% | 0.1566% |
| Net funding receipts, USDC | 0.6704 | 0.6704 | 0.8205 | 0.8205 |
| Combined spot/perp price P&L including slippage, USDC | -0.0387 | -0.1252 | -0.0344 | -0.1250 |
| Explicit trading fees, USDC | 0.0621 | 0.1243 | 0.0651 | 0.1303 |
| Minimum separate perpetual margin buffer, USDC | 65.3396 | 65.2714 | 62.6176 | 62.5490 |

The full-period trials held 0.00038 UBTC against a 0.00038 BTC short, and 0.0130 UETH against a 0.0130 ETH short. Initial spot expenditure, including its entry fee, was capped at 25 USDC. Remaining cash backed the perpetual independently; spot gains could not rescue that account.

Base costs were 7/4.5 bps spot/perpetual fees per fill plus 2 bps adverse slippage. Stress used 14/9 bps fees plus 10 bps slippage. All four fills and signed funding were included. Quantities stayed fixed, so exposure could drift with price.

## Chronological blocks

Each 40-day block independently starts with 100 USDC and opens and closes both legs. Date boundaries below are at 19:00 UTC; the end is exclusive, and modeled exit occurs 1 hour earlier.

| Block and 2026 window | BTC base | BTC stress | ETH base | ETH stress |
| --- | ---: | ---: | ---: | ---: |
| 1: February 27–April 8 | -0.1035% | -0.2468% | -0.0064% | -0.1547% |
| 2: April 8–May 18 | -0.0723% | -0.2145% | -0.0165% | -0.1503% |
| 3: May 18–June 27 | 0.0628% | -0.0575% | 0.0478% | -0.0727% |
| 4: June 27–August 6 | 0.1733% | 0.0323% | 0.1852% | 0.0348% |
| 5: August 6–September 15 | 0.1845% | 0.0369% | 0.2027% | 0.0458% |

Both markets had 3 positive base blocks and only 2 positive stress blocks. The rule required all 5 stressed blocks to be positive. Full-period stressed returns, drawdowns and separate margin buffers met their other checks, but that does not override the failed block rule.

The five blocks pay more entry/exit costs than the single full-period hold. Each block also resets quantity from its own starting prices. Their returns must not be added to reconstruct the full-period account.

## Funding diagnostic

Removing positive funding receipts while retaining negative payments changed the base-cost result as follows. Both diagnostics completed; neither produced a margin or accounting error.

| Measure | BTC/UBTC | ETH/UETH |
| --- | ---: | ---: |
| Net return without positive funding | -0.3499% | -0.3211% |
| Final equity, USDC | 99.6501 | 99.6789 |
| Retained funding debits, USDC | 0.2490 | 0.2217 |

Funding produced the positive full-period return. The price hedge by itself lost money after costs. This diagnostic is not an acceptance test; it identifies the revenue source.

## Remarks and provenance

- This is an adaptive extension chosen after HYPE failed. The BTC/ETH perpetual histories were already inspected. New spot downloads do not turn those histories into an untouched holdout.
- The mechanism follows [Neutral Trade's public description](https://docs.neutral.trade/for-capital-allocators/market-neutral/hyperliquid-funding-arb). Our fixed hold omits its HLP allocation, undisclosed entry/exit criteria and automatic rebalancing; it does not establish that provider's returns.
- Spot markets `@142` and `@151` were resolved using [Unit's official token identities](https://docs.hyperunit.xyz/developers/key-addresses/mainnet/token-metadata), not ticker matching alone. Equal quantities remain a nominal hedge. Custody, redemption restrictions and wrapper depegging can break it.
- Historical oracle prices, spot fee-token deductions, net inventory, dust and executable two-leg fills remain unverified. Funding uses candle-open proxies, fees use USDC-equivalent accounting, and the 10% separate-margin check is not the exchange liquidation model. See the [protocol](../unit-carry.md).
- One 200-day position per market does not demonstrate repeatable trade success. The small positive returns in the last 2 stressed blocks do not support a consistent-return claim.

The [compact results](unit-carry-001-results.json) preserve every result field except the equity arrays, including all blocks and diagnostic errors. [Provenance](unit-carry-001-provenance.json) records the declaration, frozen input hashes, downloaded data hashes and collection outcomes. Source digests identify the local URL mapping, not archived webpage contents.

Complete equity arrays remain under `reports/unit-carry-001/`. The 7 declared source files are archived under `reports/source-snapshots/unit-carry-001/`; every archived file's SHA-256 matches the original declaration. `live_eligible`, `consistent_return_demonstrated` and `existing_strategy_gate_passed` remain false for both trials.
