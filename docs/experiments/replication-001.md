# First published-rule replication

On 2026-09-17, 42 declared comparisons produced no historical leads: 36 completed and rejected, 3 unavailable, 3 untestable. No Hyperliquid requests or orders were made. The [full ledger](replication-001-ledger.md) retains every result and rejection; [provenance](replication-001-provenance.json) freezes the inputs, rules and code. See [sources and adaptations](../replication.md) before comparing this with published results.

These were separate simulated 100 USDC accounts at 25% entry allocation. Hourly tests used the existing 200-day caches; 15-minute tests aggregated the 14-day pair caches. Return percentages are net account returns over those windows, not annualized yields. Historical oracle prices were unavailable, so funding uses the candle-open proxy.

## Cross-market breadth

| Rule | Intended markets | Completed | Historical leads |
| --- | ---: | ---: | ---: |
| Connors R2 | 11 | 10 | 0 |
| Alvarez RSI5 | 11 | 10 | 0 |
| Bollinger Method I | 11 | 10 | 0 |
| BTC session reversal | 1 | 1 | 0 |
| ETH session reversal | 1 | 1 | 0 |
| 15-minute reversal | 7 | 4 | Exploratory only |

This table summarizes the frozen ledger. There were no single-asset leads or multiple markets passing the same rule. The session rules each apply to a single market by design.

## Positive totals that still failed

| Adaptation | Base return | Stress return | Closed trades | Why rejected |
| --- | ---: | ---: | ---: | --- |
| Alvarez RSI5, SOL | 1.800% | 0.347% | 23 | Only 3/5 base blocks and 2/5 stress blocks positive; fewer than 30 trades |
| Alvarez RSI5, BTC | 1.166% | 0.042% | 18 | Only 3/5 blocks positive in each cost case; fewer than 30 trades |
| Alvarez RSI5, XYZ100 | 0.923% | -4.612% | 45 | All stress blocks lost money |

BTC's 72.2% observed win rate came from 18 trades. That is insufficient evidence for a high-success strategy. SOL had the highest base return in this batch, but ranking it after testing 42 comparisons makes it a selected result, not an independent discovery.

## Research remarks

- The BTC session adaptation lost 10.246% at base costs and 21.609% under stress. ETH's 0.139% base gain became a 12.469% stress loss. Published Kraken results did not survive this Hyperliquid implementation and window.
- Fifteen-minute reversal lost between 18.515% and 24.857% at base costs across the 4 testable markets. Repeated turnover overwhelmed any usable edge. No maker fill or latency advantage was assumed.
- S&P 500 lacked the declared hourly history. Gold, silver and XYZ100 had inactive five-minute intervals. Those trials remain in the denominator instead of being filled with invented bars.
- None of the RWA comparisons passed. Lower actual fees could change totals, but retrospectively selecting a favorable fee schedule would not validate the strategy. An account-specific, historically valid schedule needs its own predeclared test.
- Saved XYZ100 metadata reports growth mode enabled but omits its activation timestamp. Its fee-scale timestamp alone cannot establish the growth-mode history. Official documentation examples are not observations of this dataset. The evidence gap is tracked in [issue 28](https://github.com/glitch-trading/glitch-core/issues/28); no discounted re-screen was run.
- The terminal funding fix in issue 23 was applied before declaring this batch. Positions close at the last covered open after boundary funding. Older report versions are preserved.
- No parameters were changed after inspecting these returns. The next study tests a different mechanism, matched HYPE spot/perpetual funding carry, under issue 25. It does not replace these failures.
- Review found a control-reporting defect tracked in [issue 26](https://github.com/glitch-trading/glitch-core/issues/26): an insolvent benchmark could suppress otherwise valid candidate metrics. None of this batch's untestable cases followed that path. Schema 2 fixes the reporting without changing strategy rules or gates.

The software-correction reproduction in `reports/replication-002` preserves all 42 original candidate statistics and decisions exactly; only control-error reporting and declared source hashes change. Its [provenance](replication-002-provenance.json) identifies schema 2. This is the same hypothesis batch, not 42 new trials. Its exact offline replay also passed.

See the [replication instructions](../replication.md) for running the current schema. Both historical runtime reports are local ignored artifacts. The original seven source files are preserved under `reports/source-snapshots/replication-001/`, with hashes matching its declaration. Missing original inputs or changed code must fail replay rather than silently regenerate another experiment.
