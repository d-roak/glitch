# Hourly breakout and funding signal example

The package exposes two fixed technique IDs through `glitch.techniques.TECHNIQUES`.
Both accept a batch of validated hourly history and `None` for parameters.
They return one signed byte per completed candle. Values `-1`, `0`, and `1`
mean short, flat, and long target directions for the next open.

| Technique ID | Inputs at the decision | Rule |
| --- | --- | --- |
| `breakout_24_12` | Current close and earlier highs and lows | Enter beyond the preceding 24-bar channel. Exit beyond the opposite side of the preceding 12-bar channel. |
| `funding_carry_24` | Funding timestamps strictly before the candle end | After 24 consecutive hourly observations, go against the sign of mean funding when its magnitude exceeds 0.00001. Funding at the next open is excluded. |

Batch inputs expose decimal scalars through read-only field protocols. The
caller owns dataset validation and must supply chronologically ordered hourly
candles with consistent OHLC values. The test passes immutable tuples from a
synthetic dataset. The package can import independently of the legacy research
package, so the legacy signals remain an independent comparison.

## Run the synthetic check

From the checkout root, run the same suite as CI.

```sh
uv sync --locked
uv run pytest
```

To inspect just the worked example, use the test file below.

```sh
uv run pytest -v python/tests/batch_techniques_test.py
```

For each signal, the test compares every direction with the legacy
`quant.candidates.signals_for` output. The causality guard checks 64 reproducibly
selected decision positions, including the first and last. It reports no
mismatch when both truncating the batch and changing prices and rates after the
selected decision preserve that direction. Rejection cases check nonfinite
funding, an hourly gap and an invalid close.

The fixture also runs the legacy paper evaluator for native BTC and HIP-3
`xyz:GOLD`, using each market's declared size precision. It checks that both
cost cases have fills and exercise fees and funding across the full window and
all five chronological blocks. The stress case uses higher fees and slippage
and excludes funding receipts. This synthetic run establishes signal parity
and exercises legacy costs. It carries no performance or live eligibility claim.

## Remaining integration

The Rust study runner in [#190](https://github.com/ziku-io/glitch/issues/190)
is needed for the Arrow adapter, study TOML, runner report and byte comparison
of complete trials. That comparison must include all five blocks, base and
stress accounting, reasons and unavailable markets. Run it on the synthetic
fixture in CI and on the owner's existing cached datasets via `just parity-real`
once those entry points exist. Existing history is exploratory and reused.
