# UTC-hour drift challenger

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

Remaining work includes the other feature families, funding-clock indicators,
study declarations, integration with the purged evaluator and UTC-day
permutation, and durable ledger entries including failed trials. Any run on
previously inspected history is exploratory.
