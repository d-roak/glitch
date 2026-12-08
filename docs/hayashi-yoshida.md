# Shifted Hayashi–Yoshida estimator

The offline `glitch_stats::lead_lag` API evaluates a predeclared, strictly
increasing grid of integer millisecond lags. Each row gives the overlap count,
covariation and normalized score when measurable, or a status explaining why
the lag has no score. The report retains all lags and all exact ties at the
nonzero maximum absolute score. A plateau yields a set of lags.

[Hoffmann, Rosenbaum and Yoshida (2013), section 3.2](https://arxiv.org/pdf/1303.4871)
form increments on half-open observation intervals and multiply increments
whose intervals overlap after shifting. On the full series supplied to this
API, a positive lag shifts follower intervals earlier. Equivalently, it shifts
the leader intervals later. Intervals that share only an endpoint contribute
zero pairs. This API uses one caller-supplied window for each stream for both
signs. The paper's finite observation design uses sign-dependent boundaries.

Normalization divides covariation by the product of the square roots of the
two full-series sums of squared increments. The denominator is fixed across
the grid, so it preserves absolute covariation rankings in exact arithmetic.
Asynchronous intervals can reuse increments in several products, so the
normalized score can exceed one in magnitude. It is an exploratory contrast
score.

The only float inputs are dimensionless levels. Changes, squared-variation
norms, covariation and normalized scores are computed with binary64. Timestamps
and counts are integers. The API accepts no monetary values. A future adapter
must keep raw prices in exact arithmetic, document and check its conversion
boundary, and split streams at recording gaps before evaluation.

## Reading archived observations

Use `glitch_collect::ticks::lead_lag::read_pair` with a local finalized capture
and a `PairRequest` declaring BTC's follower (ETH or SOL), an inclusive
receipt-time window and quote-gap, source-age and clock-divergence limits in
milliseconds. Both markets must be declared in the verified archive. The
adapter returns the verified archive hashes alongside the request.

Both BBO streams must span the window within the declared limits on one
connection. The adapter withholds paired quotes on gaps, invalid BBOs, receipt
or source time reversals and excessive clock divergence. It records source
and receipt timestamps separately and preserves timestamp ties in archive
order. Maximum receipt age combines exchange clock offset and transport lag.
Wall/monotonic divergence measures recorder clock behavior. Neither quantity
identifies true one-way latency or provides a bound on exchange clock offset.

Each midpoint is the exact decimal average of the best bid and ask, encoded
as a string. This adapter uses no binary64 values. The estimator still needs
an explicit, checked conversion to dimensionless levels and a timestamp tie
policy. The adapter's receipt-time bounds are an input to a retrospective
study, with the separate delayed order-flow replay available for causal
feature construction.

Synthetic fixtures check interval accounting, lag direction, exact midpoint
accounting and archive coverage. The declared cross-asset feature and target
study, paired clock sensitivity, chronological stability and placebo trials
remain open. No market recordings have been evaluated by this module.
Hyperliquid BBO observations are venue-local proxies for external settlement
sources.
