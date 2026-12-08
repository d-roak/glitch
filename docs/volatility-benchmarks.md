# One-minute volatility benchmarks

Use `glitch.models.volatility.benchmark(asset, source, closes)` separately for BTC, ETH and SOL. Pass a contiguous sequence of completed UTC minute closes that were available at their stated timestamps. This interface rejects duplicates, gaps, non-minute timestamps and unsupported prices. Assign `Source.HYPERLIQUID` to archived Hyperliquid closes. They are a proxy for Chainlink or Binance settlement. Assign `Source.SYNTHETIC` to fixtures. Every report is exploratory.

| Frozen trial ID | Next-minute variance forecast |
| --- | --- |
| `trailing_rv_60@1` | Mean of the last 60 squared minute price changes |
| `ewma_094_seed_60@1` | Seed with the same 60-change mean, then update with 0.94 times the previous variance plus 0.06 times the latest squared change |

[RiskMetrics, §5.2.1](https://my.liuc.it/MatSup/2006/F85555/rmtd.pdf#page=82) weights the most recent squared return by one minus the decay, gives the preceding return an additional factor of decay, and carries that geometric series forward recursively. Using 0.94 per minute, starting with the 60-return mean, and using arithmetic price changes are frozen adaptations. Neither trial uses a fitted parameter or selects a setting based on the sample.

At time t the module includes the close at t and forecasts the variance of the price change ending at t + 60 seconds. With one price change per minute, the realized variance proxy is that following squared change. The report evaluates both forecasts on the same rows. It reports mean QLIKE, `log(forecast) + realized / forecast`, and mean squared error, `(realized - forecast)²`. A zero target remains valid. If either forecast is zero, both trials omit that row from those means, and the ledger retains each trial's zero count and the common scored count. When all rows are omitted, both losses are absent. [Patton, equations 5–6](https://public.econ.duke.edu/~ap172/Patton_vol_proxies_JoE_2011.pdf#page=3)

Input prices are Decimal and checked for float round-trip. Changes are computed from Decimal prices and converted to float for squaring. Variances and losses are floats. Dividing the minute variance by 60 and taking the square root gives `Forecast.sigma` in price units per square-root second. The property converts via the shortest round-tripping Decimal representation and returns no sigma for zero or values outside the supported `scenario_up` magnitude range.

The paired comparison reports EWMA loss minus trailing RV loss, so a negative difference favors EWMA. It uses exactly the common scored rows for each metric. With at least 30 pairs and positive estimated sampling variance, it adds an approximate 95% interval, a Diebold–Mariano statistic and a two-sided normal-reference p-value. Otherwise only the mean difference is reported. The whole comparison is absent when there are no pairs.

For each metric, center the scored differences by their paired mean and put zeros at omitted minute positions in that centered series. Sum the squared centered values and add twice the sum of lagged products weighted by `1 − lag/6` for lags one through five. Divide the square root of that sum by the scored count to obtain the standard error of the paired mean. This preserves UTC elapsed lags and estimates uncertainty conditional on common scoring coverage. The five-minute bandwidth and 30-pair minimum are frozen adaptations. These exploratory intervals assume a normal approximation and can miss dependence beyond five minutes. All comparison values are floats. [Diebold and Mariano, §1.1](https://users.ssc.wisc.edu/~behansen/718/DieboldMariano1995.pdf#page=2)

The tests exercise the estimates and their units using synthetic paths. The benchmark API emits the two fixed trials in memory. Persisted declarations and trial ledgers, archived-input evaluation, the remaining estimator families, and downstream TWAP scoring remain follow-up work for #74.
