# First public tick recording

Issues: [capture and quality #31](https://github.com/glitch-trading/glitch-core/issues/31), [fixed imbalance diagnostic #32](https://github.com/glitch-trading/glitch-core/issues/32).

The hour recording started on September 16, 2026 at approximately 17:33 UTC (September 17, 02:33 in Seoul). It covers BTC, ETH, SOL, HYPE, gold, crude oil, the XYZ100 index and Nvidia perpetuals. One public WebSocket carries 24 subscriptions. No wallet, HTTP polling, orders or transfers are involved.

Local raw data: `reports/ticks-001/`. Data files are gitignored. The collector archives its source and hashes its chunks; offline analysis also has an isolated source snapshot in `reports/source-snapshots/ticks-probe-001/quant/`.

## Acquisition checks

Five bounded smoke runs preceded the hour. Preserve every run:

| Run | Result | Reason or observation |
| --- | --- | --- |
| `ticks-smoke-001` | Incomplete | Parser assumed trade side `S`; actual public messages use `A` and `B`. |
| `ticks-smoke-002` | Incomplete | Book acknowledgements include explicit default options. |
| `ticks-smoke-003` | Complete, 30.320 seconds | All 24 subscriptions; default 20-level books arrived about every 5 seconds. |
| `ticks-smoke-004` | Incomplete | Fast book messages include an explicit `fast:true` field. |
| `ticks-smoke-005` | Complete, 20.321 seconds | All 24 subscriptions; 826 records; 33–36 fast-book messages per asset; no disconnects. |

Three single-subscription wire probes confirmed schema details without persisting trader addresses. The full recording uses fast 5-level books. The final smoke's largest book source gap was 669 ms. Early buffered quotes reached 2.483 seconds of age, so the fixed 2-second freshness rule excludes them.

## Fixed experiment

See [the protocol](../ticks.md) for every rule and command. The queue-imbalance mechanism comes from [Gould and Bonart](https://arxiv.org/abs/1512.03492); our 1-second delay, 30-second hold and fixed thresholds are an adaptation. No logistic model is fitted. The thresholds and cost stresses were recorded in issue #32 before outcomes were inspected.

Only executable-side quote markouts are measured. Missing or stale exits censor observations. A canceled observation does not become a zero-return trade. Completed-only averages can therefore be biased. No reported result is account profit or permission to trade.

The fixed round-trip stresses are 9 and 18 bps. [Hyperliquid's fee schedule](https://hyperliquid.gitbook.io/hyperliquid-docs/trading/fees) lists a 4.5-bps base native-perpetual taker rate per side, with account and HIP-3 modifiers. The two stresses do not establish an upper bound on every RWA fee. Current growth mode, deployer settings and account discounts need separate evidence. Funding and additional execution slippage are not deducted in this quote diagnostic.

## Recorded data

The recording finished at 18:48:08 UTC. It saved 328,156 records, including 177,871 trade events, in 60 gzip chunks. Compressed size is 14,737,308 bytes; raw records total 123,775,475 bytes. All 24 subscriptions were acknowledged. Source archives, declaration hashes, chunk hashes and record totals passed offline verification.

Process time was 3,600.076 seconds; wall time was 4,494.336 seconds. The difference is consistent with host suspension, although the precise cause was not confirmed. There were 3 connection attempts and 2 detected disconnects. The largest fast-book receipt gap was 659.963 seconds. `complete=true` is a timer/protocol result; `continuous_connection=false` and the receipt gaps prevent any claim of an uninterrupted hour.

The short reconnect intervals in the quality report start when disconnection was detected. They do not measure the earlier silent period. Use receipt gaps as well. Buffered quotes were as old as 261.836 seconds after resumption. The fixed freshness rule excluded them. No fast-book snapshot was empty, locked or crossed.

Trade deduplication found 177,870 unique `(time, coin, tid)` events, 1 duplicate and 232 bootstrap events before the declaration. There were 177,638 unique post-declaration trades. These are observed public trades, not our fills.

## Diagnostic results

The probe kept the original first wall-clock hour: 17:33:14–18:33:14 UTC. The additional final 14.9 minutes remain in the raw files but were excluded from this experiment. There were 664 candidate entries, 640 completed observations and 24 censored active observations. Each asset had 3 censored observations. No missing exit was assigned zero profit.

Values below are mean basis points per completed quote observation. Gross already crosses the spread on entry and exit. The last column is the fraction above zero after the 9-bps stress, not a measured profitable-fill rate.

| Market | Completed | Gross bps | After 9 bps | After 18 bps | Positive after 9 bps |
| --- | ---: | ---: | ---: | ---: | ---: |
| BTC | 80 | +1.55 | -7.45 | -16.45 | 12.50% |
| ETH | 80 | +2.41 | -6.59 | -15.59 | 20.00% |
| SOL | 80 | -0.81 | -9.81 | -18.81 | 18.75% |
| HYPE | 81 | -0.29 | -9.29 | -18.29 | 23.46% |
| Gold | 79 | -0.39 | -9.39 | -18.39 | 12.66% |
| Crude oil | 80 | -1.04 | -10.04 | -19.04 | 0.00% |
| XYZ100 | 80 | +0.17 | -8.83 | -17.83 | 2.50% |
| Nvidia | 80 | -1.28 | -10.28 | -19.28 | 2.50% |

All 8 markets and all 40 populated asset/time bins had negative means after the 9-bps stress. The third 10-minute bin had no completed observations for any asset because of the missing/stale data. It remains in every report. See [all aggregate results and quality checks](ticks-001-results.json) and [full provenance](ticks-001-provenance.json).

## Remarks

ETH had a positive gross mean in all 5 populated bins, but its +2.41-bps overall mean did not cover the fixed cost stress. This is a reason to distinguish a price-direction signal from a profitable execution strategy. It does not validate ETH trading, particularly with censored observations and one short window.

The RWA observations do not rescue this candidate. Three RWA gross means were negative; XYZ100's was only +0.17 bps. Fees, funding, order-size constraints and additional slippage remain unverified for actual execution. Lower current HIP-3 fees cannot be assumed from the symbol alone.

No passing strategy, consistent return or account profit was established. A new horizon or threshold would be a new trial and would need fresh data. These inspected ticks cannot become an untouched holdout again.

## Timer fix and verification

[Issue #33](https://github.com/glitch-trading/glitch-core/issues/33) records the wall/monotonic discrepancy. After the hour finalized, the collector was changed to stop when either duration budget expires. Progress reports now expose wall elapsed time and signed clock divergence. Seven failing clock regressions became passing; a backward-clock control stayed bounded. The original recording and its archived source were not rewritten.

A sixth smoke run verified the updated collector: 15.132 seconds on both clocks, 1,203 records, all 24 acknowledgements and no disconnects. The temporary idle-sleep guard exited with the original collector. No collector remains running.

The final `just verify` gate passed 1,104 tests in 48.39 seconds, strict mypy on 68 source files, Ruff and both package builds. Exact archived-source replay reproduced every saved diagnostic field without querying the exchange. No trades, commits or pushes were performed.
