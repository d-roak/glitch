# Initial strategy screen

No candidate passed the research gates. No real order was placed.

## Data and method

Public Hyperliquid mainnet BTC, ETH and SOL, each with 4,800 hourly candles and hourly funding. Window: February 27, 2026, 19:00 UTC through September 15, 2026, 19:00 UTC. Each asset was evaluated independently with 100 simulated USDC; these are separate experiments, not a shared portfolio.

Fixed candidates before evaluation: moving-average trend windows 8/32, 16/64 and 24/96 hours; mean reversion at 1% from the 24-hour average or 2% from the 48-hour average. The first 60% of data is training, the next 20% validation, and the last 20% holdout. Candidates must have positive training and validation returns; selection uses validation return only. No passing candidate means remain flat.

Each new position uses at most 25% of current equity, with no subsequent size adjustment until the signal changes. Current Hyperliquid lot precision is applied and entries below 10 USDC are skipped. Fees are 4.5 basis points per fill, confirmed from the public account fee endpoint. Base slippage is 2 basis points per side; stress slippage is 10. Signals enter at the next bar open. Exits, fees and funding are included.

## Holdout results

| Asset | Selected candidate | Ending simulated USDC | Net return | Stress return | Closed positions |
| --- | --- | ---: | ---: | ---: | ---: |
| BTC | 48-hour / 2% mean reversion | 97.45 | -2.55% | -2.82% | 7 |
| ETH | None; flat | 100.00 | 0.00% | 0.00% | 0 |
| SOL | None; flat | 100.00 | 0.00% | 0.00% | 0 |

BTC's bar-close drawdown was 4.97%. Its simulated fill fees totaled 0.1515 USDC and net funding received was 0.0308 USDC. These amounts are modeled, not measured execution costs. Neither ETH nor SOL had a candidate pass development selection, so the holdout remains in cash.

## Reproduction

Dataset and JSON report artifacts are local under `datasets/` and `reports/`, both ignored by git. Reports include dataset SHA-256, all development results, fixed parameters, holdout equity and individual simulated fills. Preserve the files; the exchange exposes only recent candle history.

```sh
uv run glitch research --dataset datasets/btc-initial-4800h.json --sz-decimals 5 --output reports/btc-reproduction.json
uv run glitch research --dataset datasets/eth-initial-4800h.json --sz-decimals 4 --output reports/eth-reproduction.json
uv run glitch research --dataset datasets/sol-initial-4800h.json --sz-decimals 2 --output reports/sol-reproduction.json
```

Output creation refuses overwrites. A reproduction is an accounting check, not a new independent experiment. This holdout has now been inspected; new strategy development requires future data or another predeclared evaluation window.

## What remains unknown

Simulated opens do not measure queue position, partial fills, spread jumps, latency or liquidation. Funding marks use candle opens. Historical minimum notional and precision changes are not modeled. The fee report for manually initiated trades must reconcile actual fill fees, rebates and funding; slippage additionally requires a recorded arrival quote. No historical result grants permission to trade real funds.

Sources: [Hyperliquid fees](https://hyperliquid.gitbook.io/hyperliquid-docs/trading/fees), [funding](https://hyperliquid.gitbook.io/hyperliquid-docs/trading/funding), [API](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/info-endpoint).

## Report version 2

The figures above are the original version-1 experiment, whose stress case increased slippage only. Version 2 adds a separate fee-only stress case: at least 9 bps per fill for native markets (twice the supplied fee), or at least 27 bps for qualified RWA markets (three times the supplied fee), with base slippage unchanged at 2 bps. This case must also remain positive before a candidate can qualify for forward paper observation. It does not authorize live trading.

Version-2 reproduction added this sensitivity. Preserve the original reports rather than overwriting them or treating a new sensitivity as an untouched holdout. The original return columns have not been recalculated. RWA resume rejects historical declarations.

## Report version 3

Current reproduction commands write version-3 reports, which close positions at the last covered candle open after boundary funding and suppress entries there. This corrects the uncovered end-boundary settlement in earlier single-asset simulations ([issue 23](https://github.com/glitch-trading/glitch-core/issues/23)). Use a new output directory; `run.command` uses `reports/rwa-v3`. Historical results above remain unchanged and are not corrected results or new holdout evidence.
