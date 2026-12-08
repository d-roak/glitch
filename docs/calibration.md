# Offline binary temperature scaling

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
