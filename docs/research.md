# Research protocol

Every experiment identifies its coin, network, dataset filename and hash, candle interval, time range, strategy parameters, fees, slippage, funding policy and annualization. The input dataset is immutable once used in a result.

Current research commands use `quant/paper.py`: directions are `-1`, `0` or `1`, observed at a close and executed at the next candle open. Entry size is rounded down to the current lot size, with fees reserved and a 10 USDC minimum. Quantity stays fixed until direction changes; every test segment closes its final position. The older fractional close-to-close evaluator in `quant/backtest.py` is a separate baseline and does not produce these research reports.

Each market starts with its own simulated 100 USDC and a 25% entry allocation. These separate accounts are not a portfolio. Five chronological blocks reset account capital and positions; causal indicator history carries forward. The blocks and correlated markets are not statistically independent.

Positive funding is paid by a long and received by a short. Actual settlement uses oracle price; the dataset lacks historical oracle prices, so the engine approximates them with candle opens. The expanded screen's stress case discards receipts but retains payments, increases fees and raises slippage. This combined sensitivity cannot isolate each cost's contribution. An insolvent simulation is rejected rather than allowed to recover from negative equity.

Evaluate a fixed baseline before a strategy. The included moving-average signal is only a control, not a recommendation. Select parameters on an earlier chronological training segment, lock them, then assess the untouched later segment. Do not tune on the holdout. Record drawdown, turnover, sample length and assumptions next to return metrics.

Promotion requires a reproducible holdout result after conservative costs, stable behavior across adjacent windows, review of data gaps and a paper-trading observation period. It does not imply a live edge. Never claim a strategy is profitable from an in-sample backtest.

## Expanded strategy comparisons

`uv run glitch research-batch --output reports/strategy-batch-001` evaluates a fixed list across the existing saved datasets. Use a new output directory; overwriting results is rejected. A declaration containing candidate names, cost assumptions and code/data hashes is written before evaluation. Every completed trial has a JSON report; `ledger.md` retains results and rejection remarks for every candidate and market.

The original datasets have already been inspected. New comparisons on them are exploratory, even when split chronologically. Do not relabel them as untouched holdouts. New parameters or a larger candidate universe increase selection bias and require another declared experiment; repeating an identical run only checks reproducibility.

Trade win rates include entry and exit fees, adverse fill prices and modeled funding. Average gains, average losses, expectancy and losing streaks must accompany win rate. A nominal 95% Wilson lower bound is descriptive only: serial dependence and multiple comparisons prevent treating it as evidence of future success. Profit factor is undefined when there are no losing trades.

There is no historical order-book depth in these datasets. Maker fill rates, spread changes, partial execution and off-hours liquidity cannot be inferred from hourly candles. Drawdown is measured at bar closes; intrabar insolvency checks do not supply an intrabar drawdown series.

Sources: [funding settlement](https://hyperliquid.gitbook.io/hyperliquid-docs/trading/funding), [fee schedules and deployer shares](https://hyperliquid.gitbook.io/hyperliquid-docs/trading/fees).
