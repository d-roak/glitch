# Unit spot/perpetual funding carry

This paper study buys a Unit-wrapped spot token and shorts the corresponding native perpetual on Hyperliquid. Default mode tests exactly two nominal hedges: UBTC/BTC and UETH/ETH. The separately declared `--sol-only` extension tests USOL/SOL alone. It makes no deposits, bridges, transfers, withdrawals or orders, and does not read a wallet.

The mechanism comes from [Neutral Trade's funding-arbitrage description](https://docs.neutral.trade/for-capital-allocators/market-neutral/hyperliquid-funding-arb). Our fixed-quantity hold benchmark omits that provider's HLP allocation, automatic rebalancing and undisclosed entry/exit criteria. It does not replicate the complete provider strategy or establish its returns.

The frozen declarations use the phrase `discretionary_entries` in their adaptation label. That was an imprecise description of omitted rules, not verified evidence of human discretion. The provider describes automated adjustments. Original declarations remain unchanged for provenance.

This extension follows the rejected HYPE carry study. Choosing another pair of assets after those results is adaptive historical research, not untouched out-of-sample evidence. The costs, horizon and carry acceptance gate are unchanged.

## Run and replay

```sh
uv run glitch research-unit-carry --data-root . --output reports/unit-carry-002
uv run glitch research-unit-carry --data-root . --output reports/unit-carry-002 --replay
uv run glitch research-unit-carry --data-root . --output reports/unit-sol-001 --sol-only
uv run glitch research-unit-carry --data-root . --output reports/unit-sol-001 --sol-only --replay
```

Run from the algorithm repository. The output directory must be new. The runner declares source identities, rules and input/code hashes before collection. It preserves both intended trials, including missing data and failure reasons. Replay checks saved artifacts against recomputed results without network requests or file changes.

`unit-sol-001` already exists locally: use its replay command, or choose a new output for a new collection. `unit-carry-002` is an example new directory, not a completed study. The original BTC/ETH `unit-carry-001` requires its original source snapshot after the SOL-mode extension changed the runner's code hash. Preserve its declaration. The 7 original files are under `reports/source-snapshots/unit-carry-001/`; restore them into an isolated copy of `quant/` and call the archived `run_unit_carry(data_root, output, replay=True)` directly. The current CLI passes the new mode argument and is not part of that old snapshot.

The runner reuses `datasets/btc-initial-4800h.json` and `datasets/eth-initial-4800h.json`, including their existing funding events. Native metadata comes from `reports/pairs-001/native-metadata.json`; spot metadata comes from the saved `reports/carry-001/data` collection. Each spot candle request must match its perpetual dataset's exact 200-day hourly window. The two windows need not have the same end time.

Only the two missing spot candle windows are collected. The shared weighted API pacing remains active, with a maximum of four HTTP attempts and no additional funding requests. The first HTTP 429 or budget exhaustion stops all remaining collection. Failed or partial studies are retained, not overwritten or silently retried. Use a new declared study for a later attempt.

SOL-only mode instead reads `datasets/sol-initial-4800h.json` and requests one matching spot window. It does not read BTC/ETH datasets or collect their spot data. Its declaration records selection after the HYPE/BTC/ETH rejections. Costs and acceptance rules remain unchanged.

## Token identities

The [issuer's mainnet token metadata](https://docs.hyperunit.xyz/developers/key-addresses/mainnet/token-metadata) supplies the identities below. The runner requires the exact token ID and a USDC token-0 quote pair from cached metadata. A matching ticker alone is insufficient.

| Native perpetual | Spot token | Expected token ID |
| --- | --- | --- |
| BTC | UBTC | `0x8f254b963e8468305d409b33aa137c67` |
| ETH | UETH | `0xe1edd30daaf5caac3fe63569e24748da` |
| SOL (separate mode) | USOL | `0x49b67c39f5566535de22b29b0e51e685` |

Equal token quantities are only a nominal hedge. Wrapper depegging, custody, redemption restrictions, bridge failures and conversion delays can break the relationship between a Unit token and the asset referenced by its perpetual. The study does not perform or prove redeemability.

## Accounting and acceptance

Each trial and each independent 40-day block starts with its own 100 USDC account. Spot expenditure including entry fees is capped at 25 USDC. Both legs hold equal fixed quantities rounded down to common lot precision. Remaining cash separately collateralizes the perpetual short; spot gains cannot rescue it. Trials are not combined into one deployable portfolio.

The unchanged [carry engine](carry.md) applies spot/perpetual fees of 7/4.5 bps per fill and 2 bps adverse slippage. Stress uses 14/9 bps fees and 10 bps slippage. Entry, exit and signed funding are included on both full-period and block runs. The separate zero-positive-funding diagnostic discards receipts but retains payments; it is not an acceptance criterion.

A historical carry lead requires a positive full-period stressed return, positive stressed returns in all five independently funded blocks, full-period stressed bar-close drawdown no worse than 5%, and positive independent perpetual margin. One held position cannot pass the existing 30-closed-position strategy gate. Every result retains `existing_strategy_gate_passed: false`, `consistent_return_demonstrated: false` and `live_eligible: false`.

The same model limits apply: spot fees use a USDC-equivalent proxy rather than actual fee-token inventory; funding uses candle opens rather than unavailable historical oracle prices; the 10% maintenance-margin check is a conservative proxy, not an exact liquidation model. Candles cannot establish simultaneous fills, executable depth, token dust handling or withdrawal availability. These risks remain even when a historical result is positive.

## First results

[The first study](experiments/unit-carry-001.md) rejected both markets: each had 3 negative stressed blocks despite a positive full-period return. Collection used 2 requests and exact offline replay passed. The report retains every block, the funding diagnostic, [compact results](experiments/unit-carry-001-results.json) and [provenance](experiments/unit-carry-001-provenance.json).

[The SOL extension](experiments/unit-sol-001.md) was also rejected: stressed full-period return was -0.0905%, and all 5 stressed blocks were negative. It required 1 new spot-history request; offline replay passed.
