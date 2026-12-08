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

Remaining work includes bar-return logistic features with a liquidity
interaction, study declarations, integration with probability mapping,
the purged evaluator and UTC-day permutation, and durable ledger entries
including failed trials. Any run on previously inspected history is exploratory.
