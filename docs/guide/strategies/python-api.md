---
title: Python strategy API
description: Define a signal method that returns one target per completed hourly candle.
order: 20
---

# Python strategy API

Define one local class with a callable `signal` and a constructor that takes no arguments. The runner instantiates it and calls `signal(self, batch, params)` once per evaluation. `params` is the submitted JSON object or `None` if you submit `null`.

Return an exact `array("b")` with one value per candle, in order.

| Value | Paper target |
| --- | --- |
| `-1` | Short |
| `0` | Flat |
| `1` | Long |

The decision for a completed candle normally takes effect at the next open. An unchanged target does not trigger a new entry. Replay closes exposure at the final open and cannot open a new position there.

## Input fields

<!-- BEGIN GENERATED API -->

### `Batch`

| Member | Type |
| --- | --- |
| `candles` | `Sequence[Bar]` |
| `funding` | `Sequence[FundingEvent]` |
| `validate_closes()` | `None` |

### `Candle`

| Member | Type |
| --- | --- |
| `start_ms` | `int` |
| `end_ms` | `int` |
| `open` | `Decimal` |
| `high` | `Decimal` |
| `low` | `Decimal` |
| `close` | `Decimal` |

### `Funding`

| Member | Type |
| --- | --- |
| `time_ms` | `int` |
| `rate` | `Decimal` |

<!-- END GENERATED API -->

The worker supplies immutable tuples of frozen records. Times are UTC milliseconds. A candle covers `[start_ms, end_ms)`. Funding rates are fractions, so `0.0001` means 0.01%. Trailing funding can be visible in the batch even when it was unavailable at an earlier candle. Walk funding in time order and use events strictly before that candle's `end_ms`.

Candle prices are open, high, low and close. Funding events are ordered by timestamp. `validate_closes()` raises `ValueError` on any nonpositive or nonfinite close. The `Bar` and `FundingEvent` annotations on `Batch` refer to protocols satisfied by the runner records in the table.

## Imports and reproducibility

The editor suggests these standard modules. The runner enforces operating-system restrictions on what code can do. Python imports have no module-name allowlist, and availability depends on the runner image.

| Modules | Typical use |
| --- | --- |
| `array` | Signed byte signal vector |
| `decimal` | Exact comparisons with prices and funding rates |
| `math`, `statistics` | Numeric transforms and sample summaries |
| `itertools`, `functools`, `collections` | Iteration, aggregation and rolling windows |
| `bisect`, `operator` | Search sorted data and build sort keys |

Use only the supplied inputs, explicit parameters and stable iteration order. Avoid clocks, randomness, environment-dependent values and hash-dependent ordering. Each evaluation gets a fresh worker. The [prefix check](sandbox.md) catches differences at sampled cutoffs.
