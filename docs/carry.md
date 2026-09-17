# HYPE funding carry research

This separate mechanism study holds HYPE spot and an equal fixed HYPE perpetual short. It tests whether received funding covers execution costs and changes in the spot–perpetual price difference. It is paper research, with no wallet access or orders.

The idea comes from [Noon's basis-trading risk assessment](https://forum.noon.capital/t/risk-assessment-basis-trading/101). It publishes sizing bands and margin/funding guardrails, but not its complete synchronized execution algorithm. Our parameter-free hold benchmark omits those policies; it is an adaptation, not a replication of Noon's portfolio or a prediction of its returns. HYPE is fixed from that source; the runner does not rank coins and choose a winner.

## Run and replay

```sh
uv run glitch research-carry --output reports/carry-001
uv run glitch research-carry --output reports/carry-001 --replay
```

The first command creates a new directory and declares the source, costs, rules and code hashes before requesting data. It collects the latest 200 complete UTC days of hourly HYPE spot/perpetual candles and funding. The collector resolves the native HYPE/USDC spot market from metadata, requires complete active history, and shares the existing weighted API pacing. Its hard budget is 20 public request attempts; the first HTTP 429 stops collection.

The replay command makes no exchange requests and does not modify files. It verifies the collector's declaration and input hashes, checks the full data file set, then reproduces the result and ledger byte for byte. Changed code or protocol is rejected. The source digest covers the local URL and adaptation declaration, not an archived copy of the webpage.

The first run's [results and remarks](experiments/carry-001.md) include its failed stress block. Its five frozen source files are also preserved locally under `reports/source-snapshots/carry-001/`, with hashes matching its declaration. Back up these ignored files with the input data.

Failed collection retains its partial files and an untestable result where possible. Do not overwrite or retry the same directory. An interrupted run without its final artifacts cannot be replayed as a completed study. Preserve it; a later attempt requires a new directory and a new declared window.

## Frozen accounting

Each simulation starts with 100 USDC. Spot expenditure, including the entry fee, is capped at 25 USDC. Both legs use the same fixed HYPE quantity, rounded down to their common lot precision; both entries and the spot exit require at least 10 USDC notional. The remaining cash separately backs the short, whose initial notional cannot exceed that collateral. Spot gains cannot rescue perpetual margin. There is no borrowing, rebalancing or transfer assumption.

Base fees are 7 bps per spot fill and 4.5 bps per perpetual fill, plus 2 bps adverse slippage per fill. Stress doubles the fees and uses 10 bps slippage. These are fixed research schedules based on the [base fee table](https://hyperliquid.gitbook.io/hyperliquid-docs/trading/fees), not reconstructed historical account discounts. Both scenarios retain signed funding: receipts are the mechanism under test, and negative funding remains a cost.

The zero-positive-funding diagnostic uses base execution costs, discards receipts and retains payments. A negative diagnostic is not an acceptance failure; it measures reliance on funding. If that diagnostic alone violates the margin model, its error is recorded separately from the base/stress decision.

Entry occurs at the first covered open. Exit occurs at the final covered open, after that boundary's funding settlement. The study never holds into an uncovered settlement. Each of the five contiguous 40-day blocks starts its own 100 USDC account and pays both entry and exit costs; block results are not summed into a live portfolio.

## Separate acceptance rule

A historical carry lead requires every stressed block to return more than zero, a positive full-period stressed return, full-period stressed bar-close drawdown no worse than 5%, and a positive independent perpetual margin buffer. Failure of the margin model invalidates the simulation and is recorded as `untestable` with the specific reason, rather than a return estimate. Valid simulations that fail the return or drawdown criteria are `rejected`.

This is one held position. It cannot pass the existing 30-closed-position strategy gate, regardless of the number of hourly funding events. Results always retain `existing_strategy_gate_passed: false`, `consistent_return_demonstrated: false` and `live_eligible: false`. Even a historical lead needs prospective evidence and execution validation.

## Limits and failure modes

Spot fees use a USDC-equivalent accounting proxy. Actual token-denominated fees, net received inventory and dust are not modeled, so equal executable inventory is not established. Historical funding oracle prices are unavailable; the simulator uses perpetual candle opens as an explicit proxy.

The independent perpetual account must survive a conservative 10%-of-notional maintenance proxy at sampled opens, highs and closes. This is not Hyperliquid's exact liquidation calculation. Combined drawdown uses sampled equity, not a reconstruction of simultaneous intrabar spot and perpetual marks.

Same-venue trading is not risk-free. Funding can reverse, spot and perpetual prices can diverge, one leg can fill without the other, and liquidity can disappear. Custody, outages, token events and liquidation rules remain outside this candle simulation. A positive backtest is not permission to submit either leg.
