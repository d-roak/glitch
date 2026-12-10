# Research protocol

Every experiment identifies its coin, network, dataset filename and hash, candle interval, time range, strategy parameters, fees, slippage, funding policy and annualization. The input dataset is immutable once used in a result.

Current single-asset research commands use `quant/paper.py`: directions are `-1`, `0` or `1`, observed at a close and executed at the next candle open. Entry size is rounded down to the current lot size, with fees reserved and a 10 USDC minimum. Quantity stays fixed until direction changes; every test segment closes its final position at the last covered candle's open, after any funding settlement at that timestamp. No new position opens there. The dataset excludes events at its end, so waiting until the final close would omit a possible funding settlement at liquidation. The last candle contributes no intrabar position return or funding after liquidation; two-candle segments cannot enter. The older fractional close-to-close evaluator in `quant/backtest.py` is a separate baseline and does not produce these research reports.

Each market starts with its own simulated 100 USDC and a 25% entry allocation. These separate accounts are not a portfolio. Five chronological blocks reset account capital and positions; causal indicator history carries forward. The blocks and correlated markets are not statistically independent.

Positive funding is paid by a long and received by a short. Actual settlement uses oracle price; the dataset lacks historical oracle prices, so the engine approximates them with candle opens. The expanded screen's stress case discards receipts but retains payments, increases fees and raises slippage. This combined sensitivity cannot isolate each cost's contribution. An insolvent simulation is rejected rather than allowed to recover from negative equity.

Evaluate a fixed baseline before a strategy. The included moving-average signal is only a control, not a recommendation. Select parameters on an earlier chronological training segment, lock them, then assess the untouched later segment. Do not tune on the holdout. Record drawdown, turnover, sample length and assumptions next to return metrics.

Promotion requires a reproducible holdout result after conservative costs, stable behavior across adjacent windows, review of data gaps and a paper-trading observation period. It does not imply a live edge. Never claim a strategy is profitable from an in-sample backtest.

## Initial-screen report versions

Version 2 keeps the original 10-bps slippage stress and adds a separate higher-fee case at base 2-bps slippage. Native fees are doubled with a 9-bps floor; RWA fees are tripled with a 27-bps floor. Both cases must have positive holdout returns for forward-paper eligibility. Reports identify the version, fee budget and each case's metrics. These cases isolate the modeled fee and slippage assumptions; they do not measure actual fill costs.

Version 3 changes the terminal policy to the last covered open, with funding before liquidation and no terminal entry ([issue 23](https://github.com/glitch-trading/glitch-core/issues/23)). Expanded batch declarations are now version 2 and name this policy. Version-1/2 initial-screen reports and version-1 batches remain historical artifacts: their original figures have not been recalculated. Corrected replications need new output directories and are not independent observations. The separate pair engine already used covered-open liquidation; its original reports and frozen source hashes remain unchanged.

RWA declarations pin report version and financial assumptions before fetching data. Resume validates the saved dataset's market, network and window, then reproduces each cached report offline and compares the full report, including cost assumptions, precision, results and dataset hash. A mismatch stops the run without overwriting the cached report or summary. Historical declarations are rejected with an instruction to preserve them and use a new directory; they are never silently upgraded. Reproduction adds no independent evidence.

The one-click `run.command` requires `just` and `uv` on PATH. It runs `just verify` before wallet diagnostics or public research, stops if verification fails, and uses `reports/rwa-v3` so the historical `reports/rwa-initial` and `reports/rwa-v2` artifacts remain untouched. Verification does not submit orders or load wallet credentials.

## Expanded strategy comparisons

`uv run glitch research-batch --output reports/strategy-batch-001` evaluates a fixed list across the existing saved datasets. Use a new output directory; overwriting results is rejected. A declaration containing candidate names, cost assumptions and code/data hashes is written before evaluation. Every completed trial has a JSON report; `ledger.md` retains results and rejection remarks for every candidate and market.

The original datasets have already been inspected. New comparisons on them are exploratory, even when split chronologically. Do not relabel them as untouched holdouts. New parameters or a larger candidate universe increase selection bias and require another declared experiment; repeating an identical run only checks reproducibility.

Trade win rates include entry and exit fees, adverse fill prices and modeled funding. Average gains, average losses, expectancy and losing streaks must accompany win rate. A nominal 95% Wilson lower bound is descriptive only: serial dependence and multiple comparisons prevent treating it as evidence of future success. Profit factor is undefined when there are no losing trades.

There is no historical order-book depth in these datasets. Maker fill rates, spread changes, partial execution and off-hours liquidity cannot be inferred from hourly candles. Drawdown is measured at bar closes; intrabar insolvency checks do not supply an intrabar drawdown series.

Sources: [funding settlement](https://hyperliquid.gitbook.io/hyperliquid-docs/trading/funding), [fee schedules and deployer shares](https://hyperliquid.gitbook.io/hyperliquid-docs/trading/fees).
