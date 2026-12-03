# Published strategy replications

This runner tests published rules against cached Hyperliquid history. It makes no exchange requests, reads no wallet, and cannot place orders. Missing data stays missing. It never downloads a substitute window.

Run from the algorithm repository:

```sh
uv run glitch research-replication --data-root . --output reports/replication-003
uv run glitch research-replication --data-root . --output reports/replication-003 --replay
```

The output directory must be new. Replay recomputes every result without modifying files and rejects changed inputs, code, source declarations, protocol settings, unexpected files or altered reports. Preserve failed runs; choose a new directory after a documented code correction.

Schema 2 records an insolvent benchmark as null control statistics plus an explicit `control_errors` entry. A control failure cannot erase valid candidate statistics. `replication-002` reproduces the same 42 hypotheses after this reporting fix; all candidate values and decisions match `replication-001`. It is not another 42 strategy trials. Original source files are preserved locally under `reports/source-snapshots/replication-001/` with hashes matching the original declaration; the old report requires that source for exact replay.

Schema 3 keeps malformed or mismatched datasets in the ledger as untestable and reports intended markets, completed markets, and historical lead markets per rule. One passing market is a single-asset lead. Two or more passing markets show historical breadth, with no inference of independence or out-of-sample consistency. The 15-minute baseline always has exploratory status when evaluated, even if its numerical `passes` field is true. Schema 3 replay requires a fresh declaration and matching artifacts. Use the original code and inputs to replay schemas 1 and 2.

## Frozen comparisons

The declaration records 42 intended comparisons before evaluation: 3 hourly indicator adaptations across 11 crypto/RWA markets, 2 asset-specific session rules, and a 15-minute reversal rule across the 7 markets collected for the pair study. The latter aggregates existing 5-minute candles, and rejects any inactive source candle before aggregation. Cached metadata must confirm active USDC collateral and the declared lot precision.

Hourly rules reuse the existing 200-day caches. The 15-minute rules use the 14-day pair caches. Missing S&P 500 hourly data and inactive RWA intervals remain in the ledger; the runner does not replace or omit them. Source URLs and a source-declaration digest are recorded alongside input and code hashes. That digest identifies the local source mapping, not an independently archived webpage body.

The rule implementations live in `quant/published.py`. Parameters are fixed before evaluation. These datasets have already been inspected, so neither block splits nor new strategy names create an untouched holdout.

## Sources and adaptations

- [Connors R2](https://tradingmarkets.com/recent/the_improved_r2_strategy_84_correct_with_just_6_rules_-674361): RSI2 below 65 followed by two further declines; exit above 75. We replace daily equity bars with hourly perpetual bars and check the asset's close above SMA200 only on entry. The source leaves the trend condition across setup days ambiguous.
- [Alvarez RSI5, page 9](https://alvarezquanttrading.com/wp-content/uploads/ftp/5StockMarketSecrets.pdf): buy below RSI5 20 with close above SMA200; exit above 65. We use the intermediate rule without the later SPX filter, on hourly perpetuals rather than daily stocks. Both RSI adaptations use Wilder smoothing and next-open fills.
- [Bollinger Method I](https://www.bollingerbands.com/_files/ugd/58be43_f5e967053af44fa083340cacfc5e6226.pdf): 20-bar bands at 2 standard deviations, a 125-bar bandwidth minimum and a recent squeeze before breakout. Our choices are population deviation, the preceding 5 completed bars excluding the current bar, and no optional breakout buffer. The middle-band exit is our addition; the source does not specify it.
- [BTC/ETH session reversal](https://www.mdpi.com/1911-8074/19/9/692): BTC reverses the previous day's same session at 08:00/20:00 UTC. ETH reverses its prior day session at 05:00 and holds long overnight from 17:00. We retain those hours without searching alternatives. The paper uses Kraken spot data and searched many configurations; reported performance is not independent evidence for Hyperliquid.
- [Short-horizon reversal](https://arxiv.org/html/2608.21888v1): our 15-minute rule takes the opposite sign of the completed bar's open-to-close change, with flat bars producing no position. This is a simplified baseline inspired by the paper, not a replication of its fitted logistic model. The authors identify trading costs as an obstacle.

Source win rates are not our results. Different markets, bar lengths, sizing and execution rules can reverse an apparent advantage.

## Accounting and acceptance

Each independent trial starts with 100 USDC and a 25% entry-notional cap, reserves entry fees, rounds quantity down to the declared lot, and requires a 10 USDC minimum order. Trials are not summed into a portfolio.

Signals execute at the next candle open. The delay case shifts instructions by an additional candle. No maker fills, queue priority or spread capture are assumed. Positions close at the final covered candle open after its boundary funding, before the uncovered next funding interval.

Adjacent session instructions with the same direction retain the existing fixed quantity. The original session paper multiplies session returns; our simulator does not reinvest or resize at every session boundary. Record this accounting adaptation when comparing results with the paper.

Base fills cost 4.5 bps for native perps or 9 bps for RWA perps, plus 2 bps slippage. Stress uses 9/27 bps fees, 10 bps slippage, and discards funding receipts while retaining payments. Historical oracle prices are unavailable: funding uses the containing candle open as a declared proxy. These are conservative fixed research schedules, not a reconstruction of historical growth-mode or account-tier fees.
See the [HIP-3 evidence plan](hip3-fee-evidence.md) for the coverage required before a fee-correct reproduction.

The existing historical gate is unchanged: positive returns in at least 4 of 5 chronological blocks under both base and stress costs, positive full-period returns in both, maximum bar-close drawdown no worse than 5%, at least 30 closed positions, and net profit factor at least 1.2. The additional delayed full-period return must also be positive. The 5 nearly equal blocks align to UTC hours and independently reset capital. Signals can use prior historical warmup; they cannot use future bars.

Reports include full statistics, individual net trade P&Ls, block results, and flat/always-long/always-short base-cost controls. A passing result is only `historical_lead_only`. Every report retains `live_eligible: false`; prospective testing and execution validation are still required. A 14-day sample is particularly weak evidence, regardless of the number of trades.

## What the simulator cannot prove

Candles do not establish executable depth, partial fills, cancellation behavior, exact oracle funding or RWA external-pricing sessions. High win rate alone does not establish positive expectancy. Trying more strategies until one passes increases selection bias; preserve every rejection and freeze any historical lead before collecting new data.
