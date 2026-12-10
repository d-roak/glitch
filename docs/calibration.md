# Offline binary recalibration

The pooled temperature control fits once on an earlier block and compares raw
and recalibrated probabilities on the same later rows with the existing Brier,
log loss, and reliability diagnostics. Both reports retain the label-source tag.
Use `synthetic` for fabricated outcomes and `hyperliquid_proxy` for Hyperliquid
labels standing in for contract settlement.

Guo et al. apply softmax to logits divided by a positive temperature and fit
that temperature by minimizing validation negative log likelihood (§4.2,
equation 9). In the binary case with logits u and v, the positive-class
probability is sigmoid((u − v)/T). Since the original odds are exp(u − v),
the transformed probability is sigmoid(s logit(p)) with slope s = 1/T and
intercept zero. Differentiating binary negative log likelihood with respect to
s gives the sum of logit(p) × (sigmoid(s logit(p)) − y). Its derivative is
nonnegative, so a bracketed search of that gradient finds the constrained
minimum. [Guo et al. (2017)](https://arxiv.org/pdf/1706.04599)

The slope bounds [1/64, 64], strict open input probabilities, and saturation
to representable open outputs are implementation choices. The report flags
solutions at a bound and records the slope, fixed intercept, cutoff, and fit
row count. Slopes, intercepts, probabilities, and all score quantities use
IEEE-754 binary64. Timestamps, indices, and counts are integers. Exchange
price, size, exposure, and fee amounts are outside this API.

Declare the cutoff and scoring config before evaluation. Pass earlier
out-of-fold forecasts and an untouched later block to
`glitch_stats::calibration::evaluate`. All fit labels must have settled
strictly before the cutoff. The dataset builder must verify that forecasts
and outcomes were actually available at the recorded timestamps, including
any publication delay after settlement. Use a cutoff from the outer
walk-forward plan and pass only its allowed earlier calibration rows.
This function checks timestamp separation. It cannot verify the lineage of
the upstream forecasts. Callers must record each planned run and every
failure in the study ledger. Previously inspected data is exploratory.

The regression fixture produces a Brier score of 0.1825 before scaling and
0.1600 afterward. These are synthetic scores. The fitted slope is a pooled
point estimate. Bucket estimates, uncertainty, and any use in sizing require
separate validation.

## Guarded isotonic recalibration

Declare one `IsotonicConfig` and use
`glitch_stats::calibration::evaluate_isotonic` on the same chronological
split. The fit minimizes squared error over nondecreasing maps. For a fixed
pool, differentiating the sum of squared residuals gives a fitted value
equal to the fraction of positive labels. Pool adjacent groups when their
means violate the order, then repeat against the previous group. Equal
forecast inputs share a pool and adjacent equal rates form one step.
[Niculescu-Mizil and Caruana (2005), §2.2, equation 6 and table 1](https://icml.cc/Conferences/2005/proceedings/papers/079_GoodProbabilities_NiculescuMizilCaruana.pdf)

The minimum support is a local research guard. Declare at least 200 fit
rows per step. If any final step has fewer rows, reject the trial and retain
the failure in the caller's ledger. Each step starts at its lowest fitted
forecast, with the first and last steps extending to the edges of the input
domain. Input forecasts must be strictly inside (0,1). Clip empirical rates
of zero and one to the nearest representable open probabilities when
scoring. The fit report retains the original empirical rates, support,
minimum, and cutoff. Like the score quantities, support endpoints and rates
are binary64. Counts and timestamps are integers. The step map has no
single slope or intercept.

On the synthetic two-step fixture, the later block has Brier score 0.1825
before and 0.1600 afterward. On the fixture with calibrated forecasts at the
two support points, the scores agree exactly. Real contract archives and
fitted-step uncertainty remain outside this evaluation.

## Pooled Platt recalibration

Declare a separate Platt trial using the same `Config` and call
`glitch_stats::calibration::evaluate_platt` on earlier fit rows and later
test rows. Guo et al. fit a sigmoid of an affine classifier score by
minimizing validation negative log likelihood. Given only a binary
probability, recover the score difference as x = ln(p) − ln(1 − p) and
use z = slope × x + intercept. With loss ln(1 + exp(z)) − y × z, the
intercept derivative is sigmoid(z) − y and the slope derivative multiplies
that residual by x. [Guo et al. (2017), §4.1](https://arxiv.org/pdf/1706.04599)

This implementation constrains the slope to [0, 64] for monotonicity and
the intercept to [−64, 64] to keep separated fits finite. For each slope,
solve the convex intercept problem by gradient bisection. The minimized
loss is convex in slope, with derivative given by the slope gradient at
the fitted intercept, so a second bisection locates the slope. Require two
distinct logits and both outcomes. The report flags coefficients at a
bound and records pooled point estimates in binary64, along with binary64
probabilities and scores and integer timestamps and counts. Probabilities
remain open even under numerical saturation. Fits within 1e-12 of both
identity coefficients preserve the raw probability exactly.

On a synthetic shifted fixture, probabilities 0.2 and 0.8 have observed
rates 0.5 and 0.8 on each block. Platt recovers slope 0.5 and intercept ln(2).
Later-block Brier changes from 0.250 to 0.205 and is lower than the
temperature control on those same rows. The caller must declare and log
each trial and supply split-safe forecasts as described above.

## Pooled beta recalibration

Declare beta as a separate trial using the same `Config` and call
`glitch_stats::calibration::evaluate_beta`. Kull et al. take the ratio
of two class-conditional beta densities. Cancelling common powers gives
posterior odds proportional to p^a / (1 − p)^b, where a is the difference
of the positive and negative alpha shapes and b is the reverse difference
of their beta shapes. The normalizers and prior odds go into the constant.
Taking logs gives z = a ln(p) − b ln(1 − p) + intercept, and applying
sigmoid gives the calibrated probability. The derivative of z with respect
to p is a/p + b/(1 − p), so nonnegative coefficients ensure monotonicity.
[Kull, Silva Filho, and Flach (2017), §§3.1 and 3.3](https://proceedings.mlr.press/v54/kull17a/kull17a.pdf)

The bounds and fitting procedure are implementation choices. Fit binary
negative log likelihood using a and b in [0, 64] and the intercept in
[−64, 64]. Each derivative is the logistic residual times the corresponding
feature. Profile out the intercept first, then b, using bounded gradient
bisection for each convex problem. Identical forecasts share weighted
residuals. Require both outcomes and at least three distinct forecasts.
The report records the two shape coefficients, intercept, and bound flags.
The slope with respect to the input log odds varies with p as
a × (1 − p) + b × p. There is no single beta slope for sizing. Fits within
1e-12 of every identity coefficient preserve raw probabilities exactly.
Probabilities remain open even under numerical saturation. Coefficients,
probabilities, and scores are binary64 statistics. Counts and timestamps
are integers. There is no conversion to or from monetary amounts.

The synthetic asymmetric fixture yields later-block Brier scores of 0.1891
before calibration and 0.1687 after beta calibration, below the temperature
control on the same rows. Fit and evaluation use the same split guard as
the other maps. The caller declares the trial and records its result or
failure. The beta report supplies pooled point estimates.

## Recursive logistic recalibration with forgetting

Declare an `OnlineConfig` and call `glitch_stats::calibration::evaluate_online`.
The fit replays earlier labels in availability order, treating equal settlement
timestamps as one batch. The caller must use availability timestamps that
include any publication delay. The final coefficients are frozen at the
cutoff and used for every scored forecast. Evaluation labels never update
the map.

Guo et al. (§4.1) give the affine sigmoid fit. Write x = logit(p),
v = (x, 1), and z = θ · v for slope and intercept θ. For y in {0, 1},
binary negative log likelihood is ln(1 + exp(z)) − yz. Differentiating
with respect to θ gives (sigmoid(z) − y)v.
[Guo et al. (2017)](https://arxiv.org/pdf/1706.04599)

The recursive update is a local adaptation. Start at the identity
θ₀ = (1, 0). At each settlement batch, first retain a fraction ρ of the last
deviation from identity, giving θ* = θ₀ + ρ(θ − θ₀). Take one step from θ*
against the batch mean gradient, with step size η / maxᵢ(1 + xᵢ²).
The normalization bounds sensitivity to extreme log odds because each
row's Hessian is sigmoid(z)(1 − sigmoid(z)) vvᵀ, with spectral norm at most
(1 + x²)/4. Project the result onto slope [0, 64] and intercept [−64, 64].
Retention is per settlement batch, with no decay for elapsed time alone.
Declare ρ in [0, 1) and η in (0, 1]. Tied rows are summed in canonical
forecast-probability and outcome order. Near-identity final coefficients
(within 1e-12 of both identity values) are reported and applied as identity.

Kuleshov and Liang (§3) study a bucketed recalibration meta-algorithm in a
predict-then-observe setting. Their guarantees do not apply to this
projected logistic update or its frozen evaluation block.
[Kuleshov and Liang (2016)](https://arxiv.org/pdf/1607.03594)

The report records the declared learning rate and retention, final pooled
coefficients and bound flags, the fit row and update counts, and matched raw
and recalibrated scores. Coefficients, settings, probabilities, and scores
are binary64. Counts and timestamps are integers. There is no monetary
conversion. Fixed-map evaluation uses the same chronology and provenance
guards as Platt. The caller still declares and logs each trial and failure.

## Walk-forward trial ledger

Use `calibration::evaluate_study` with a `Study` that fixes the validation
and scoring configuration, method list, and each variant's settings before
evaluation. Supply chronological out-of-fold forecasts and their label
availability timestamps. The study constructs the closed information
intervals for the existing validation planner. It uses only the planner's
walk-forward folds, with overlapping earlier labels purged and a fresh fit
at the first forecast of each test group. Earlier test rows can enter a later
fit once their labels are available. Each fold scores the full test group
with one frozen map per variant.

The serializable ledger includes the declaration, test group, cutoff, fit
and test counts, and one result in declaration order per variant per fold.
Fit or scoring failures stay in the ledger with a reason. An invalid
declaration or timeline prevents planning and returns a study-level error.
Callers must persist the declaration before the run and retain the ledger
or study-level error. The runner does not check upstream forecast lineage
or whether the supplied history was already inspected. Treat reused history
as exploratory. Scores and map parameters use binary64. Timestamps,
counts, and group indices are integers.

## Paired score intervals

Predeclare a positive `paired_hac_lags` (in UTC days) in the study or
single-split config to report paired loss differences and approximate 95%
intervals. Omitting the setting preserves the existing score reports. Each
successful variant uses its frozen map and the same forecast rows and
outcomes for both scores. For Brier and clipped log loss, let `d_i` be
calibrated loss minus raw loss. Negative values favor calibration. The
reported mean is `sum(d_i) / N`, so days with more scored rows contribute
proportionally more.

Group the residuals by forecast UTC day. Day `t` contributes
`u_t = sum(d_i on day t) - n_t * mean`, where `n_t` is its row count.
The estimating equation for the row mean has day-level derivative `-n_t`,
so the sandwich variance divides by `N²`. Reuse the Bartlett-weighted
covariance sum from the paired predictive-score gate (#67):
`S = sum(u_t²) + 2 * sum_j [(1 - j/(L+1)) * sum_t(u_t * u_(t-j))]`,
where `j = 1..L` and only observed lag pairs enter each sum. The
two-sided normal interval is `mean ± 1.959964 * sqrt(S) / N` (the implementation
uses the binary64 normal quantile).
[Newey and West (1987), equations 4–5](https://users.ssc.wisc.edu/~behansen/718/NeweyWest1987.pdf#page=2)

Keep the mean and withhold the interval if there are fewer than 30 observed
days, any missing day between the first and last observed date, more than
one declared lag per four observed days, or degenerate covariance. The day
counts measure presence of forecasts and allow partial boundary days. The
interval assumes the declared lags capture the relevant serial dependence.
It is conditional on the fitted map and evaluated rows and has no
multiple-trial correction. Each fold reports its own results in the ledger.
Scores and interval endpoints are binary64. Lags and day counts are integers.

## Pointwise reliability intervals

Predeclare a positive `reliability_hac_lags` (in UTC days) in the study or
single-split config. This setting is independent of `paired_hac_lags`.
Omit it to preserve the existing reliability reports. For each nonempty
equal-width bin, the raw and recalibrated reports group their own scored
forecasts by forecast UTC day. A forecast may move to another bin after
recalibration. Each interval describes the observed rate for the forecasts
assigned to that bin, conditional on the frozen map and bin boundaries.

Let day `t` contain `n_t` forecasts in the bin and `e_t` positive outcomes.
The observed rate `r = sum(e_t) / sum(n_t)` solves
`sum(e_t - n_t * r) = 0`. The derivative is `-sum(n_t)`, so apply the
Bartlett covariance above to `u_t = e_t - n_t * r` and divide its square
root by `sum(n_t)` to obtain the standard error. Use the same normal
quantile for a pointwise 95% interval and constrain its endpoints to
[0, 1]. This adapts Newey–West covariance to a fixed-bin event rate.
[Newey and West (1987), equations 4–5](https://users.ssc.wisc.edu/~behansen/718/NeweyWest1987.pdf#page=2)

Keep each bin's point estimate and report its observed day count and day
span. Withhold the interval if the bin has fewer than 30 observed days, a
gap within its span, more than one declared lag per four observed days, or
degenerate covariance. A day without forecasts in a bin counts as a gap
inside that bin's span, even if other bins have forecasts on that day.
The intervals are approximate and pointwise. They do not account for
fitted-map uncertainty or simultaneous coverage across bins and trials.
The existing isotonic diagnostic is separate. Interval endpoints and event
rates are binary64 statistics. Counts, spans, and lags are integers.

## Pooled Platt coefficient intervals

Set `platt_coefficient_hac_lags` to a positive number of UTC-day lags in
the split or walk-forward declaration to report approximate pointwise 95%
intervals for the pooled Platt slope and intercept. Omitting the setting
preserves the prior JSON output. Other variants keep their existing reports.

With input log odds `x` and fitted probability `q`, differentiating the
Platt loss twice gives the observed Hessian contribution
`q(1 − q) (x, 1)(x, 1)ᵀ`. Centering `x` at its Hessian-weighted mean `m`
diagonalizes the total Hessian. The slope diagonal is
`S = sum(q(1 − q)(x − m)²)` and the centered-intercept diagonal is
`W = sum(q(1 − q))`. For each fit forecast day, sum the gradient residual
`q − y` and its product with `x − m`. Divide the latter sum by `S` to
get the slope influence. Divide the former by `W` and subtract `m` times
the slope influence to return to the original intercept. Apply the
Bartlett covariance to each mean-centered daily influence series. The
inverse total Hessian already supplies the sample-size scaling.
[Affine sigmoid likelihood](https://arxiv.org/pdf/1706.04599)
[Bartlett covariance, equations 4–5](https://users.ssc.wisc.edu/~behansen/718/NeweyWest1987.pdf#page=2)

The fit block supplies all interval inputs, even when later test outcomes
are available. Keep the point estimates and day coverage when an interval
is unavailable. Withhold intervals at coefficient bounds, with numerically
singular curvature, or under the same coverage, bandwidth, and variance
guards as paired score intervals. Intervals are asymptotic and pointwise,
and depend on the declared lag window capturing relevant dependence. They
are not adjusted across coefficients, folds, or variants. Coefficients
and interval endpoints use binary64. Lags and coverage counts are integers.
This report covers the pooled fit. Asset and expiry buckets, partial pooling,
and use for sizing require separate work.

## Expiry-conditioned Platt recalibration

Declare `Variant::ExpiryPlatt` alongside pooled Platt and temperature controls
in a walk-forward study, then call `evaluate_study_with_expiries`. For one
split, use `evaluate_expiry_platt`. Pass one schedule snapshot per forecast in
dataset row order. The schedule must have been known by forecast time and its
expiry must still be in the future at that point. The caller must verify the
snapshot's lineage and row alignment. Label availability still governs
purging and fit eligibility. It does not determine bucket membership.

Declare positive, strictly increasing inclusive bounds in milliseconds, the
minimum fit rows per bucket, the pooled weight in rows, and the coefficient
HAC lag count before evaluation. The final bucket has no upper bound. Each
fold fits the pooled map on the retained earlier rows and a local map on each
eligible bucket, using the same affine sigmoid likelihood as pooled Platt.
For a bucket with `n` fit rows and a declared pooled weight of `k` rows, the
applied logit is a weighted average of the local and pooled logits with
weights `n/(n+k)` and `k/(n+k)`. Collecting the log-odds and constant terms
gives the same weighted average of each coefficient. This preserves
nonnegative slopes and the identity when both fits recover it. The fixed
weight is a local heuristic. [Affine sigmoid likelihood](https://arxiv.org/pdf/1706.04599)

A bucket with too few fit rows or an unidentified local fit uses the pooled
map. Empty buckets appear in the report. An unidentified pooled fit or invalid
expiry metadata fails the trial and the walk-forward ledger retains the error.
The report gives fit and test counts, local and applied coefficients, and
fit-day HAC intervals for identifiable local coefficients under the same
guards as pooled Platt. The local intervals exclude uncertainty in the pooled
map and the applied blend. Scores and optional paired and reliability
intervals use the full later block. Coefficients, blend weights, probabilities,
and scores use binary64. Bounds, timestamps, and counts are integers. There
are no monetary conversions.

The tests use synthetic rows. Asset conditioning, uncertainty for the applied
blend, and empirical-Bayes pooling are separate research work.
