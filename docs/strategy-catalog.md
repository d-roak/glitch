# Strategy catalog and BTC signal preview

List the available rules and export completed-bar directions from a validated
cached dataset:

```sh
uv run glitch strategies
uv run glitch strategy-signals --strategy trend_8_32 --dataset path/to/btc-1h.json
uv run glitch preview-ema-vwap --network mainnet
```

The catalog delegates the existing batch and published rules to their frozen
evaluators. The interval and any instrument restriction are listed for each
rule. Series rows are labeled with each bar's exclusive end timestamp and have
`entry: null`. Pair and carry studies retain their existing entry points.

The Rust `glitch strategies` command includes a `verdict` and `study` in each
JSON row.

| Verdict | Meaning |
| --- | --- |
| `rejected` | No comparison for the rule passed the named study's declared gates. |
| `observing` | The rule failed the named study's gates and was retained for observation on new data. This applies to `breakout_168_48`. |
| `unvalidated` | The rule awaits a study. The `study` field is `null`. This applies to `ema_vwap_3`. |

`ema_vwap_3` reports the latest completed BTC 3m bar. The public preview requests
one snapshot, ending just before the current 3m boundary, and requires a
continuous previous UTC day and the current bar's session through that
boundary. At exactly midnight the latest bar still belongs to yesterday. The
cached dataset command uses its historical end as the cutoff and inherits the
dataset format's hour-aligned window contract.

EMA uses alpha 1/2 and seeds from the previous day's first close. VWAP is the
candle HLC3 volume-weighted proxy and resets at midnight. Direction compares EMA
to VWAP. A nonzero entry requires a change to that direction from a comparable
bar in the same session. The first bar of a new UTC session and bars with no
defined VWAP yield no entry. Missing or extra bars, malformed candles, and a
request that straddles the next decision boundary fail the preview.

Outputs describe signals only. The preview has no account checks, fills or
order submission. Live eligibility is false.
