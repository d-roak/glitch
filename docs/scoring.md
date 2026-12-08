# Offline binary forecast scoring

`glitch_stats::scoring::evaluate` compares a binary forecast with frozen references
on one chronological dataset. Each row supplies a binary outcome and the recorded
availability time of all its probabilities, strictly before settlement. Use a
base rate estimated from labels available before evaluation. The scorer validates
the supplied timestamps and source tags. The study that assembles the rows must
verify those facts against archived inputs.

The config, dataset, and every row must agree on `label_source`.
Use `synthetic` for fabricated outcomes.
Use `hyperliquid_proxy` for candle or tick substitutions, even when studying the
same underlying asset as a Polymarket contract. The report carries that tag.
Use `polymarket_settlement` only for outcomes verified against the contract's
settlement rules. Such rows require both the market midpoint and the executable
ask-implied probability. The plain normal scenario may be supplied where
applicable. Every supplied baseline must cover the entire dataset. Missing
optional baselines appear as null. Supply probabilities after any exact price,
size, and fee accounting upstream.

For binary outcome y, the Brier score averages (p − y)². The logarithmic score
averages the negative natural log of the probability assigned to the realized
outcome. Its clipping at 10⁻⁶ and 1 − 10⁻⁶ caps endpoint penalties and makes it
insensitive to forecast differences within each clipped tail. Brier skill
divides Brier by the reference Brier and subtracts the ratio from one. A perfect
reference or an unrepresentable ratio produces null skill.

Murphy's identity applies to the forecasts replaced by the mean within each
equal-width bin. With bin weights given by their sample shares, reliability is
the weighted squared gap between mean forecast and observed frequency,
resolution is the weighted squared gap between bin and overall frequencies,
and uncertainty is the overall Bernoulli variance. Expanding the quadratic gives
binned Brier = reliability − resolution + uncertainty. Raw Brier is reported
separately. ECE weights the absolute forecast-to-frequency gap by the same
shares and is descriptive. Bins are indexed from zero, right-closed, and include
probability zero in the first bin. Empty bins are omitted.

The isotonic curve pools equal probabilities first, then merges neighboring
blocks in decreasing order of empirical frequency until the frequencies are
nondecreasing. Each reported block includes its forecast range, observation
count, and fitted frequency. This uses evaluation outcomes for diagnostics.
It cannot serve as a fitted recalibrator on that same evaluation window.

Report scores, skill, decomposition components, ECE, probabilities, and
frequencies are IEEE-754 binary64. Counts and bin indices are integers.
The logarithm uses fixed arithmetic and a range-reduced series to avoid
platform-specific system math. Use a round-trip float parser when exchanging
reports as JSON. Offline fixtures check that the JSON boundary preserves bits.

Before evaluating a study, declare its variants, grid points and chronological
splits. Record every outcome, including errors and unavailable data, in the
study trial ledger. Archived history already inspected is exploratory. The
scorer has no standalone study runner or ledger writer.

Methods: [Waghmare and Ziegel](https://arxiv.org/html/2504.01781),
[Murphy](https://doi.org/10.1175/1520-0450(1973)012%3C0595:ANVPOT%3E2.0.CO;2),
[Dimitriadis et al.](https://arxiv.org/html/2008.03033), and
[Guo et al.](https://arxiv.org/abs/1706.04599).
