# Intraday drift challengers

## UTC-hour drift

Baur, Cahill, Godfrey and Liu (2019) report time-specific Bitcoin return
anomalies that did not persist across time. De Nicola (2021), §3, studies
intraday patterns using UTC and reports return autocorrelation on Bitstamp.
These studies motivate testing clock effects. The estimator below is a
repo-specific adaptation to hourly log returns, with a zero prior for drift.

- [Baur et al., publisher record](https://doi.org/10.1016/j.frl.2019.04.023)
- [De Nicola, published article](https://ledger.pitt.edu/ojs/ledger/article/download/213/212/1232)

Fit separately for one asset and one source per training fold. Group completed,
nonoverlapping one-hour returns by their opening UTC hour. Let `m_h` and `n_h`
be the sample mean and count for hour `h`, and `s²` the pooled within-hour
variance (sum of squared within-hour deviations divided by residual degrees
of freedom). With a working model of a zero-centered hour effect with
variance `τ²`, the sample mean has second moment `τ² + s²/n_h`. Averaging
the noise-corrected second moments across observed hours and flooring at
zero yields the plug-in estimate of `τ²`. Conditional normal updating then
gives the fitted hour feature `m_h × τ²/(τ²+s²/n_h)`, with zero returned
when `τ²` is zero. At fixed positive variances the weight increases with
the sample count. Unseen hours and insufficient data give explicit errors.
The model uses a common within-hour variance as a working assumption. The
shrinkage formula does not provide inference under serial dependence.

The fixed trial variants are `utc_hour_positive` and `utc_hour_negative`.
They use the same fitted means with opposite signs. The output is a signed
return feature, with probability mapping and scoring left to a declared
study. Input log returns, sample moments and feature values are dimensionless
`f64` statistics. No prices, sizes, exposure or fee values cross this API.
If a future caller uses Hyperliquid inputs, its declaration must identify
the series as a proxy for the relevant Chainlink or Binance settlement source.

## BTC/ETH/SOL relative drift

[Liu, Tsyvinski and Wu, §3.2](https://economics.yale.edu/sites/default/files/2022-10/LiuTsyvinskiWu2019%20COMMON%20RISK%20FACTORS.pdf#page=11)
sort cryptocurrencies into portfolios each week and measure momentum as
the return spread between high and low quintiles. To adapt that ordering
to three assets, compute each asset's trailing log return
`r_i = ln(close_end / close_start)` at a common five-minute boundary.
Rank the three returns from lowest to highest, averaging tied ranks.
For a continuous measure with zero cross-sectional mean, use
`x_i = r_i − (r_BTC + r_ETH + r_SOL) / 3`. The challenger feature is
`+x_i` or `−x_i`. This is a Glitch adaptation of the ranking idea. The
paper's portfolio evidence concerns a different universe and horizon.

The fixed grid contains both signs at 1, 3, 6 and 12 five-minute bars, for
eight distinct trials. A caller supplies three completed, contiguous
return windows from the same source and records their availability.
The feature rejects stale boundaries, mixed windows, missing assets and
data that arrived after the decision. It accepts a feed delay within the
current five-minute interval if every input is already observable.
Log returns, centered values and ranks are dimensionless `f64`
statistics. Prices and financial amounts are outside the feature API.
Hyperliquid inputs must be labeled as proxies for Chainlink or Binance
settlement in any downstream study.

## Time-series momentum and reversal

Shen, Urquhart and Wang estimate a linear regression of the last session
return on earlier returns. In their specification combining the first and
penultimate signals, the first includes the overnight move and has a positive
coefficient, while the penultimate half-hour has a negative coefficient.
The signed predictor contributions are the fitted slope times each earlier
return. See equations (3)–(5) and Table 1 of the
[authors' accepted manuscript](https://centaur.reading.ac.uk/100181/3/21Sep2021Bitcoin%20Intraday%20Time-Series%20Momentum.R2.pdf).

Glitch adapts that signed predictor contribution to binary log odds. The
rolling return is `r_h = ln(close_end / close_start)`, with the end at the
latest completed five-minute boundary. Dividing by a positive same-horizon
log-return standard deviation gives the dimensionless feature `r_h / sigma_h`.
A fixed unit slope produces `delta_logit = c × r_h / sigma_h`, with
`c = +1` for momentum and `c = −1` for reversal. A downstream study adds
this offset to baseline log odds. The fixed grid crosses 1h and 4h with both
signs. The session definition, fitted slopes and return target in the
paper differ from these rolling windows, unit slopes and binary target.

The caller supplies the return from a contiguous window and a dated scale
for the same asset, source and horizon. A study must declare how it computes
the scale using past available data. The API checks window alignment, scale
horizon and timing for both inputs, and rejects invalid statistics. Log
returns, scales and log-odds offsets are dimensionless `f64` statistics.
No financial amount crosses this boundary. Hyperliquid inputs must be
labeled as proxies for Chainlink or Binance settlement in any downstream
study. Fixture tests cover the arithmetic and input rejection.

## Funding-clock indicators

[Hyperliquid's funding documentation](https://hyperliquid.gitbook.io/hyperliquid-docs/trading/funding)
specifies hourly payments. The [perpetuals API reference](https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/info-endpoint/perpetuals#retrieve-predicted-funding-rates-for-different-venues)
shows the scheduled next funding time for the native perpetual venue.
[Kim and Hansen](https://arxiv.org/abs/2607.09426) motivate clock-phase
diagnostics with their Binance perpetual study. Glitch uses a calendar
hypothesis around the Hyperliquid schedule, with no coefficient or funding
effect taken from that study.

For an as-of schedule with next funding boundary `F`, the prior scheduled
boundary is `F − 1 hour`. At decision time `t`, the before indicator is one
on `[F − 5 minutes, F)`. The after indicator is one on
`[F − 1 hour, F − 55 minutes)`. Outside each window its indicator is zero.
The fixed grid contains the positive and negative sign for each indicator.
The window is one five-minute bar wide on each side, with the boundary
assigned to the after window of the new cycle. The caller supplies the
schedule observable during the current cycle and refreshes it at rollover.
A missing eligible schedule leaves the trial observation unavailable, even
outside the active windows. A downstream declaration must substantiate the
historical schedule and bind each input to its native BTC, ETH or SOL series.

The features are signed, dimensionless integers. They use decision time
and the scheduled clock only, with no financial amounts or float conversions.
Hyperliquid returns used with these features must be labeled as proxies for
Chainlink or Binance settlement. The fixture checks establish feature
arithmetic and input rejection.

## Bar returns and relative volume

[Zaremba et al., Eq. (2) and Fig. 6](https://www.wir.ue.wroc.pl/docstore/download.seam?entityId=UEWR7ecdb098c7354a42be49464ed67786d4&entityType=article&fileId=UEWR135bdc5e34ad49868fe8a5e77fa021c7#page=1)
fit a daily cross-sectional lagged-return slope and then estimate it separately
by liquidity class. In Eq. (2), the prediction is an intercept plus a slope
times the trailing return. Fig. 6 lets the slope vary across classes based on
inverse Amihud illiquidity. This motivates testing a slope that varies with a
market activity measure. Glitch uses a five-minute volume proxy and a binary
target, with no coefficient or empirical result carried over from the paper.

The fixed grid crosses 1, 3, 6 and 12 completed five-minute bars with both
signs. For a trailing log return `r`, set `x = tanh(r / 0.01)` and
`s = sign(r)`, with zero assigned at a flat return. Let `v` be the final
bar's volume divided by the positive mean of the preceding 12 bars, excluding
that final bar. The contrast `q = (v − 1)/(v + 1)` is zero at normal volume
and bounded in magnitude by one. A trial uses `z = ±(x, s, x × q)`. At
fixed weights the return coefficient varies linearly with `q`. This is a
volume-activity interaction, with no spread or price-impact measurement.

Fit one asset and source per purged training fold. Given baseline log odds
`b`, the trial predicts log odds `b + w·z`. Minimize the mean Bernoulli
negative log likelihood plus `||w||²/2` subject to nonnegative weights.
Constraining the weights keeps opposite orientations distinct during fitting.
Free slopes could absorb a sign flip and produce the same trial twice.
The projected-gradient solver takes 64 steps of size 0.5 from zero. The
logistic curvature is at most 1/4, each predictor is bounded by one, and
the penalty adds unit curvature, giving a gradient Lipschitz bound of 1.75.

The API checks current completed window alignment, input availability,
chronological decisions, both label classes and that labels were available
by the training cutoff. The caller supplies contiguous same-source bars,
causal baseline logits, label definitions and the declared fold purge.
Log returns, relative volume, predictors, weights, residuals and log odds
are dimensionless `f64` statistics. No financial amounts cross this API.
Hyperliquid candles must be identified as proxies for Chainlink or Binance
settlement. Fixture tests cover arithmetic and rejection.

## Synthetic walk-forward and ledger

`glitch_lab::bar_drift_study::run` freezes all eight bar variants in a new
local registry before fitting. The dataset record binds a local JSON fixture
and its provenance by SHA-256. A fixture is one synthetic series of ordered
five-minute decisions with a boolean `up` label, `label_available_ms` within
one bar after the decision, and optional `bar1`, `bar3`, `bar6` and `bar12`
feature values. Each value uses the bar feature schema above. The caller
supplies the group count, initial training groups, embargo and evaluator
digest. The split uses expanding windows and treats the decision through
label availability as a closed interval for purge. Each fold fits from
scratch on the retained training rows.

For each test fold the report includes its cutoff, train and test counts,
and mean Brier loss for the challenger and a fixed 0.5 baseline on the same
labels. Log odds, probabilities and Brier losses are IEEE-754 binary64
statistics. The ledger records every signed variant. A cell with a missing
required window or an invalid fold is untestable and records the reason.
This fixture study verifies fitting, scoring and trial accounting.

### Whole-UTC-day permutation diagnostic

`glitch_lab::bar_drift_study::run_daily_null` declares a separate study
with the same eight signed bar variants, the split, a caller-supplied
seed and nominal alpha, and 1,000 draws per fold. Each test fold must start
at midnight UTC and contain at least two whole, contiguous UTC days of
five-minute decisions. An incomplete fold makes that trial untestable and
the ledger records the reason.

The diagnostic holds the fold's trained predictions and 0.5 baseline fixed.
It shuffles full days of labels within that held-out fold, preserving the
order and UTC clock phase of observations within a day. No labels cross
fold boundaries. For each draw, gain is baseline minus challenger mean
Brier loss, rounded to integer billionths. This rounding is for ranking
dimensionless statistics. The fold report includes the observed and null
gains and the upper-tail Monte Carlo p-value numerator and denominator,
counting ties in the tail. The null assumes exchangeable days in that fold.
The nominal results are per-fold diagnostics without a correction across
folds or variants. They provide no aggregate selection gate.

Remaining work includes study integration for the other challenger families
and a separate cached-data study that binds causal baselines, features and
settlement labels or explicit settlement proxies. Any run on previously
inspected history is exploratory.

## Synthetic time-series walk-forward

`glitch_lab::time_series_drift_study::run` registers the two signed trials
for each of the 1h and 4h horizons in a new local ledger before evaluation.
It reads a hashed synthetic fixture for one series with ordered five-minute
decisions. Each row has `decision_ms`, `label_available_ms`, `up`, and
optional `hour1` and `hour4` return windows. Each window contains
`start_ms`, `end_ms`, `available_ms`, and `log_return`. Windows must
represent contiguous completed bars within the dataset's declared coverage.

Each fold estimates the same-horizon sample standard deviation from the
purged training rows, using the centered sum of squares divided by
`n − 1`. The fitted scale is held fixed across that fold's test rows.
The two signs share the estimator and use opposite additive log-odds
offsets from a fixed 0.5 synthetic baseline. The report records fold
cutoffs, row counts, the scale's last training timestamp, sigma and paired
mean Brier losses. Returns, sigma, log odds, probabilities and losses use
dimensionless IEEE-754 binary64. Missing or invalid input for either
horizon is ledgered as untestable for its two signs.

### Time-series UTC-day permutation diagnostic

`glitch_lab::time_series_drift_study::run_daily_null` declares a separate
study with the same four signed variants, the split, a seed, nominal alpha
and 1,000 draws per fold. It uses the same held-out UTC-day alignment,
label shuffle, integer gain scale and upper-tail diagnostic as the bar
study. Each fold fits its scale once on the purged training rows and holds
its predictions fixed while permuting labels. Every signed trial receives
a ledger outcome, including an untestable result with the fold and reason
if a test block lacks complete aligned UTC days.

These synthetic studies verify accounting and causal fitting. Remaining work
includes integrating funding-clock variants into
studies and evaluating the grid on cached data with causal market baselines
and verified settlement labels or explicit settlement proxies.

## Synthetic UTC-hour walk-forward

`glitch_lab::hour_drift_study::run` registers both UTC-hour orientations in
a new local ledger before evaluating a hashed single-series synthetic
fixture. The fixture contains strictly increasing, UTC-aligned
`HourReturn` rows inside the declared coverage, with availability exactly
one hour after the start. The synthetic binary label is a strictly
positive hourly return. Flat or negative returns are down. Gaps are
allowed, and a test hour absent from training makes the trial untestable.

The splitter purges training on each row's closed interval from hour
start through availability. An hour ending at the first test decision
is purged. Each fold fits the existing shrinkage estimator once per trial
using the retained hourly returns. At each held-out hour start, the
signed fitted hourly mean is the log-odds offset from a fixed 0.5
baseline, with unit slope as a fixture-only mapping. Both forecasts
score against the same hourly labels. Each trial reports fold cutoffs,
last training availability, row counts and paired mean Brier losses,
or records why it was untestable. Returns, fitted means, log odds,
probabilities and losses use dimensionless IEEE-754 binary64. No
financial amounts cross the interface.

A whole-UTC-day label shuffle preserves the label counts at each clock
hour. With predictions fixed by hour inside a fold, it preserves the
paired Brier gain and gives a degenerate null for this challenger.
A clock-specific null and cross-trial inference remain open. The
fixture verifies causal fitting and trial accounting.

## Synthetic relative-drift walk-forward

`glitch_lab::relative_drift_study::run` registers all eight signed
relative-return variants for one explicitly declared target asset before
evaluation. The hashed fixture specifies that same target and supplies
ordered five-minute decisions with its synthetic directional label and
label-availability timestamp within one bar. Optional `bar1`, `bar3`,
`bar6` and `bar12` panels each contain three completed, contiguous
return windows from the same synthetic source. Invalid or unavailable
held-out panels leave an untestable result for the affected trials.

The splitter purges overlapping label intervals. The fixture uses the
signed centered log return as a unit-slope offset from a fixed 0.5
baseline, without fitting any coefficients. The evaluator scores both
forecasts on the same labels and holds the forecasts fixed during 1,000
within-fold whole-UTC-day label shuffles. The report names the target and
trial and records the cutoff, row counts, paired Brier losses and the
nominal per-fold permutation diagnostic. Incomplete UTC days produce
untestable outcomes. The null assumes exchangeable days within each
test fold. It supplies no cross-fold or cross-trial significance claim.

Returns, log odds, probabilities and losses use dimensionless IEEE-754
binary64. Permutation gains are rounded to integer billionths for ranking.
The fixture exercises scoring and trial accounting and uses no prices,
financial amounts, market baselines or settlement observations.
