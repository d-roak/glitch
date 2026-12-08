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

The synthetic tests cover lag direction and interval accounting. Archive
loading, source and receipt clock diagnostics, delayed features, chronological
stability, and timestamp and blocked-placebo trials are still open. No market
recordings have been evaluated by this module. Any Hyperliquid series used
later is a venue-local proxy for an external settlement source.
