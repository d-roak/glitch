# Relative-value research

The [first trial](experiments/pairs-001.md) rejected both crypto models and marked both RWA pairs untestable. No profitable strategy was established.

Run the fixed pair experiment once in a new directory:

```sh
uv run glitch research-pairs --output reports/pairs-001
```

This command downloads public history and evaluates simulated trades. It never loads a wallet, signs a request or submits orders. Expect several minutes of deliberate pacing. Do not launch parallel runs to make the download faster.

Verify the saved results later without network requests or file changes:

```sh
uv run glitch research-pairs --output reports/pairs-001 --replay
```

The command refuses an existing directory unless `--replay` is specified. Replay recomputes every result from saved datasets and compares the complete reports and summary. Changed source hashes, parameters, data or nested results are rejected. It does not refresh missing history or overwrite a report.

## Frozen trial

The declaration is written before the first network request. It fixes 336 hours of completed five-minute candles ending at the preceding UTC-hour boundary, hourly funding, all four pairs and the implementation hashes. Each market is downloaded once, including ETH shared by two pairs. `--hours` accepts 168 through 336; replay requires the original value. A shorter window is for bounded checks, not repeated window selection after inspecting returns.

| Pair | Relationship hypothesis |
| --- | --- |
| BTC / ETH | Broad crypto relative value |
| ETH / SOL | Large-cap smart-contract assets |
| xyz:SP500 / xyz:XYZ100 | Broad US equity index versus technology-heavy index |
| xyz:GOLD / xyz:SILVER | Precious metals relative value |

These relationships are hypotheses. Correlated assets need not have a stable, tradable spread. The same history may overlap earlier research; it is historical exploration, never prospective evidence. All pairs remain in the output, including metadata failures, missing history and rejected models.

## Signal and costs

The model fits `log(left) = intercept + beta * log(right) + residual` on the first 60% of history only. It freezes that fit for the validation and holdout portions. A candidate needs a beta between 0.25 and 4, a positive residual variance and an AR(1) half-life between 1 and 12 bars. This diagnostic does not prove cointegration or future mean reversion.

The strategy fades a residual between 2 and 4 standard deviations from its training mean. It requires the modeled convergence distance to cover estimated round-trip costs plus a 2 bps buffer. It exits on convergence to 0.5 standard deviations, a 12-bar holding limit, or a 4-standard-deviation relationship break. A break disables further entries in that evaluation segment. Decisions use closed candles; fills occur at a later candle open.

A break observed while flat also disables entries, and cancels any pending delayed entry. The simulator liquidates at the final covered candle's open, before the next funding boundary for which no settlement record exists. It never opens a new pair at that terminal open. Base time-limit exits hold for 60 minutes; the extra-bar delay stress can extend this to 65 minutes.

Each pair has an independent simulated 100 USDC account. Maximum entry gross exposure is 50% across both legs, including entry fees. Beta determines the split, quantities round down to current lot precision, and each leg needs at least 10 USDC notional. Rounding that changes the hedge ratio by more than 5% rejects the entry. These are separate experiments, not four allocations from one wallet.

Base fills pay 4.5 bps per leg for native markets or 9 bps for RWA markets, plus 2 bps adverse slippage. No maker fill, rebate or growth-mode discount is assumed. Both entry and exit legs pay costs; historical funding applies to open positions. Funding marks use candle-price approximations, not historical oracle observations.

Higher-fee, 10 bps slippage and extra-bar execution-delay cases test fragility. A separate funding stress discards credits but keeps debits. Flat and directional controls expose returns that may come from ordinary exposure rather than the residual signal. A positive historical result remains a candidate for new forward evidence. `live_eligible` is always false.

## Request limits

The runner is sequential and has a hard budget of 50 HTTP attempts. A normal complete download needs 23 calls: 2 universe metadata requests and 3 requests for each of 7 unique markets. Partial funding pages can need more calls. Every attempt, including a retry if enabled elsewhere, consumes the budget.

This command stops all further requests on the first HTTP 429 or exhausted budget. Remaining markets become untestable. It does not spin, silently restart or retry the run. Ordinary invalid market data is recorded per market so unrelated valid markets can still be evaluated.

The public client also shares a conservative weighted request limiter across local processes. It reserves at most 240 request-weight units in a rolling minute, including response-size allowances, and records server cooldowns. Other machines, other software and stricter server limits can still cause rate limiting. A saved failed run is evidence of a failed collection; keep it unchanged.

## Artifacts and limits

- `declaration.json`: frozen window, universe, fee assumptions and code hashes.
- `native-metadata.json`, `xyz-metadata.json`: validated active-market and USDC-collateral observations.
- `*-dataset.json`: immutable candles and hourly funding for each successfully collected market.
- `collection.json`: file hashes, failed collections and actual request-attempt count.
- `pair-*-report.json`, `summary.json`: complete accounting, model decisions and provenance.

Hashes detect inconsistent local edits; they are not externally timestamped proof that files were never rewritten together. The command validates saved schemas and recomputes results instead of trusting a cached success flag.

The carry collector in [issue 25](https://github.com/glitch-trading/glitch-core/issues/25) adds the documented `spotMeta` request type to `public_http.py`. Earlier pair declarations include that file's source hash, so exact replay requires the source recorded by the original declaration. Keep those declarations and reports unchanged; do not replace their hashes to make newer code appear identical. Original reports remain historical evidence, not evidence that a changed implementation reproduced them.

The four source files frozen by `pairs-001` are preserved locally in `reports/source-snapshots/pairs-001/`; their SHA-256 values match the original declaration. Use them in an isolated research checkout for that replay, never overwrite the active source tree. These ignored snapshots must be backed up with the original input data.

Five-minute bars cannot establish HFT execution quality. Simultaneous modeled fills omit partial hedges, queue position, cancellation races and intrabar liquidity. Current lot sizes are only a proxy for historical exchange rules. Equity and commodity pricing sessions, oracle-source freshness and contract-roll effects remain unresolved. Zero-volume bars are refused rather than treated as executable markets.

Before any strategy can be considered for real execution, collect new timestamped books and trades and test non-atomic two-leg fills, actual costs and ordinary network delays. This experiment does not enable RWA execution or change the existing native-only execution boundary. Work is tracked in [issue 22](https://github.com/glitch-trading/glitch-core/issues/22).
