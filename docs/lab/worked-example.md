# Reproduce two hourly batch techniques

The [study declaration](worked-example.toml) freezes 22 cells across 11 intended
markets and two techniques. Each available cell evaluates the full window and
five chronological blocks under base and stress costs. Each block starts with
fresh capital. The experiment reuses inspected history and keeps live execution
eligibility false.

| Technique ID | Inputs at the decision | Rule |
| --- | --- | --- |
| `breakout_24_12` | Current close and earlier highs and lows | Enter beyond the preceding 24-bar channel. Exit beyond the opposite side of the preceding 12-bar channel. |
| `funding_carry_24` | Funding timestamps strictly before the candle end | After 24 consecutive hourly observations, go against the sign of mean funding when its magnitude exceeds 0.00001. Funding at the next open is excluded. |

Both implementations are registered in `glitch.techniques.TECHNIQUES`. They
take validated hourly history through read-only Decimal field protocols and
return one signed byte per completed candle. Values `-1`, `0`, and `1`
mean short, flat, and long target directions for the next open.

## Replay Python signals with Rust

The public wheel exposes `glitch.engine.replay_hourly` for direct offline
replay. From the checkout root, run the same synthetic example CI uses against
both the editable install and the built wheel.

```sh
uv sync --locked
uv run --offline --locked pytest -v python/tests/hourly_replay_test.py
```

The [fixture](../../python/tests/hourly_replay_test.py) calls each registered
technique with a `Batch` and passes its signed directions to the Rust replay.
The replay takes a list of candle rows `(start_ms, open, high, low, close)`,
a list of funding rows `(time_ms, rate)`, and a list of directions. All prices,
rates, and money inputs are decimal strings. Pass initial cash, exposure,
minimum notional, lot precision, fee and slippage in basis points, and the
funding credit policy explicitly as keyword arguments.

The returned JSON names the engine `hourly-paper-v1` and sets
`live_eligible` to false. It includes fills with fees, initial cash followed by
one marked equity value per candle, net funding debits, and skipped entries.
Money values are decimal strings. Invalid replay inputs raise an exception.

The replay rounds decimal products to 24 fractional places with half-even
rounding. It rounds the entry budget down, unit cost up, and the final order
size down to the declared lot precision. Funding at the open applies to the
position carried into that open, including the terminal exit. Intrabar funding
uses the candle open as a mark proxy. The replay rejects insolvent paths.

## Historical TOML comparisons

The [Python parity declaration](worked-example.toml) and the [native comparison
declaration](native-hourly.toml) are preserved alongside their former harnesses
in [the archive](https://github.com/glitch-trading/glitch-core/tree/python-final/tools). Those comparative harnesses depended on
the retired Python evaluator for legacy metrics. The active offline walkthrough
above uses the wheel's direct Rust replay interface.

### Historical reference

The archived batch covered ten markets and retained S&P 500 as unavailable.
Its breakout returned losses in all ten base and stress cases. Funding carry
had four positive base markets and zero positive stress markets. Neither rule
passed the archived market gate. To compare a native run to those results,
match the cache SHA-256 values under `provenance/` to the archived declaration
before comparing windows and cost cases. [Archived declaration](../experiments/strategy-batch-001-declaration.json)
and [complete trial ledger](../experiments/strategy-batch-001-ledger.md).
