# Statistics parity vectors

[The statistics vectors](../provenance/statistics_parity_v1.json) capture the Python reference for #174.
The synthetic cases are generated and checked offline by
[statistics_parity_test.py](https://github.com/glitch-trading/glitch-core/blob/python-final/quant/statistics_parity_test.py) at `python-final`.

| Fixture | Rust parity check |
| --- | --- |
| `flip_funding_*` | Reconcile gross PnL less both fill fees and signed funding. Exercise settlements at the flip timestamp and inside a bar, with funding receipts either credited or discarded. |
| `gross_win_net_loss` | Count a price gain with negative net PnL as a loss. |
| `flat`, `single_win` | Preserve undefined metrics and the one-win Wilson lower bound. |
| `loss_streak_broken_by_breakeven` | Check mixed win/loss averages, profit factor, and a zero PnL resetting consecutive losses. |
| `chronological_split` | Place splits at `[301, 402]` for 503 candles. Preserve training and validation metrics when only holdout candles change. Capture the reference return for each development block and the holdout. |

Each trade case contains candles, funding events, funding policy and the paper
result to feed to the future Rust metrics. Equity includes initial capital
followed by bar-close values with terminal liquidation reflected in the final
point. Tests also exercise missing bars, odd fill counts, invalid fill pairs
and an equity mismatch.

Python uses Decimal throughout `trade_statistics`, including Wilson's
`1.96` constant, square root, win rate and profit factor. The vectors retain
the exact values as strings under a 28-digit half-even context. Compare parsed
decimal values exactly. Zero sign and trailing zeros are serialization details
unless the eventual wire format specifies them. The `1e-18` reconciliation
threshold is part of the Python algorithm. The port still needs to demonstrate
decimal parity and document any float operation order and bit comparisons for
its new functions.

The Rust workspace and engine result from #162 and #173 are prerequisites for
the Rust implementation. These vectors preserve the reference while those
interfaces are in review. They do not establish Rust parity or change the
Python calculation.

## Phase 2 issue drafts

File and link these under their parent issues after Phase 1 lands. Each draft
uses pure `f64` functions with explicit diagnostic results, deterministic
fixtures, and documented operation order and parity expectations.

| Parent | Draft scope |
| --- | --- |
| #66 | Port scoring rules and reliability bins. Pin boundary assignment, empty bins and probability endpoint handling. |
| #67 | Port paired block bootstrap and HAC intervals. Pin paired alignment, lag and block conventions, seed and draw order. |
| #68 | Port purged, embargoed and combinatorial splits. Verify chronology and exclusion of overlapping label windows. |
| #69 | Port PSR and DSR. Require explicit sample size and pin behavior for short or degenerate samples. |
| #70 | Port PBO and FDR. Pin tie handling, ordering and adjustment behavior against small reference cases. |
| #73 | Port blocked permutation with seeded `rand_chacha`. Pin block construction, draw order and the tail-count convention. |
