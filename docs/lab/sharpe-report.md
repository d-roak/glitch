# Report-only Sharpe diagnostics

For a new study, freeze the trial grid, return window and cost case before
evaluation. For each cell with a return stream, record its outcome and returns
together using the Rust `TrialLedger::record_daily_returns` API. Supply one
simple net equity return per completed UTC day, including inactive days and all
applicable costs. The caller must compute these from the appropriate paper
equity series and supply the same declared window and cost case throughout the
family. Each position size, fill price and cost remains in exact decimal
accounting. Record cells with no return history through `TrialLedger::record`.

Write the resulting report to a new study output directory.

```sh
cargo run --locked --offline -p glitch-lab -- sharpe-report declaration.toml registry.sqlite3
```

The command opens the registry read-only and writes JSON to stdout. Reports use
the declaration digest and enumerate every declared cell, including pending and
negative outcomes. Inherited trials are reported separately because the
declaration supplies only a count. Inherited trials without returns, incomplete
families, different daily windows, and degenerate samples make family-wide DSR
unavailable. Rows with usable samples can still show PSR against a zero
benchmark. Existing records and frozen declarations retain their original
format and identity.

## Estimators

- Daily Sharpe uses sample standard deviation. PSR uses standardized central
  moments with divisor T, including non-excess kurtosis, and the Sharpe
  standard error in Eq. 11 of [The Sharpe Ratio Efficient Frontier][psr].
- DSR evaluates PSR at the expected maximum null Sharpe from Eqs. 1–2 of
  [The Deflated Sharpe Ratio][dsr]. The variance is the population variance of
  the daily Sharpes across the declared family. The test reproduces the
  paper's 0.1132 benchmark and 0.9004 DSR for 100 trials, and 0.9505 for 46 trials.
- The effective count applies Eqs. 8–9 of the same paper to aligned daily
  returns. This implementation clamps negative mean pairwise correlation to
  zero, uses a zero benchmark at one trial, and interpolates linearly between
  one and two trials. The raw-count DSR is shown alongside the effective-count
  DSR so that the sensitivity to estimated dependence is visible.
- The two-sided sanity indicator shows whether the absolute IID mean-return
  t statistic exceeds 3. It is an adaptation for ad hoc screens. Daily
  aggregation limits intraday dependence but daily observations can still
  be serially dependent. Short histories also make correlation and higher
  moments noisy. Treat both DSR values and the t statistic as descriptive.
- The JSON names its binary64 fields. The ledger persists exact decimal
  strings. It requires each return to round-trip through the shortest binary64
  decimal representation with equal decimal value, and each return to be at
  least −100%. Convert an equity series to a suitable explicit decimal return
  precision upstream if necessary.

These outputs do not enter any chronological or cost gate. The seeded noise
and planted-signal tests check statistical behavior on synthetic data. Reports
on previously inspected history are exploratory.

[psr]: https://www.davidhbailey.com/dhbpapers/sharpe-frontier.pdf
[dsr]: https://davidhbailey.com/dhbpapers/deflated-sharpe.pdf

The fixed seed-69 diagnostic runs 256 sets of 24 trials with 128 days each.
The best noise trial fell below DSR 0.5 in 121 sets, short of the predeclared
129-set majority target. Adding a 0.006 daily mean to one trial produced a
selected DSR above 0.95 in all 256 sets. Neither measurement changes a gate.
