# RWA strategy screen

Crude-oil perpetuals (`xyz:CL`) passed the historical screen for forward paper observation. No real orders were submitted. Forward observation has not started, and no result demonstrates live profitability.

Later evidence: the [expanded strategy batch](strategy-batch-001.md) rejected this candidate under full-period drawdown and stronger cost stress. Preserve the initial result as experiment history; it is not a current approval for forward promotion.

## Fixed experiment

The screen uses 4,800 hourly candles from February 27, 2026, 19:00 UTC through September 15, 2026, 19:00 UTC. Candidates and the 60/20/20 chronological split match the [crypto screen](initial-screen.md). Each market has an independent simulated 100 USDC account, with 25% entry exposure. These accounts cannot be added together as a portfolio result.

The fee budget is 9 basis points per fill, with 2 basis points of base slippage and 10 in stress. This is a conservative research assumption, not a reconstructed historical fee schedule or an observed execution cost. Funding and lot rounding are included. Only USDC-collateralized markets qualify.

## Results

| Market | Selection | Holdout return | Stress return |
| --- | --- | ---: | ---: |
| Crude oil (`xyz:CL`) | 8/32-hour trend | +3.12% | +1.77% |
| Gold, silver, copper | None; flat | 0% | 0% |
| Technology index (`xyz:XYZ100`) | None; flat | 0% | 0% |
| NVIDIA, Tesla | None; flat | 0% | 0% |
| S&P 500 (`xyz:SP500`) | Incomplete candle coverage | Not evaluated | Not evaluated |

Crude oil ended the 40-day holdout at 103.1237 simulated USDC. It closed 33 positions, paid 1.5096 USDC in modeled fees, and received 0.6993 USDC in modeled funding. Maximum bar-close drawdown was 2.90%; the stressed run ended at 101.7699 USDC with 3.21% drawdown. Intrabar drawdown can be larger.

Candidates for the other complete markets failed the training/validation requirement; their holdouts remain in cash. Missing S&P 500 history was not replaced or shortened to produce a score.

## Reproduce without retuning

```sh
uv run glitch screen-rwa --output reports/rwa-initial --resume
```

The local directory contains the declaration written before fetching, exchange metadata, per-market datasets and immutable reports. Resume preserves the declared window and reuses successful reports after checking their dataset hashes and experiment parameters. It retries incomplete markets only. Rate-limited public requests have bounded retries.

## Evidence still needed

The crude-oil holdout has now been inspected. Selecting it across multiple markets adds selection bias, even though each market's candidate selection used training and validation only. Do not tune against this holdout or treat repeated runs as independent evidence.

Freeze the candidate before collecting future observations. Record decision-time bid/ask, session closures and gaps; next-bar opens do not establish executable liquidity. Stock and commodity perps also have off-hours oracle and funding behavior that hourly candles cannot explain. The current execution library does not support these qualified markets.

A future paper run must establish fill realism and drawdown before an operator considers real-money testing. The CLI cannot place orders. Actual spread, slippage and account fees remain unmeasured.
