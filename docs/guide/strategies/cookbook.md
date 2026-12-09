---
title: Strategy cookbook
description: Paste three small Python strategies into the editor and try them on mock hourly data.
order: 80
---

# Strategy cookbook

Paste one example at a time into an editable strategy and save a new version. Run the [backtest form](backtests.md) on a covered window with parameters `{}`. Start with a mock archive to exercise the editor and runner. A funding example on that archive stays flat because its funding rates are zero.

## Flat baseline

```python
from array import array

class Flat:
    def signal(self, batch, params):
        return array("b", [0] * len(batch.candles))
```

| Line | Purpose |
| --- | --- |
| 1 | Import the required signal array type. |
| 3 | Define the sole strategy class with an implicit no-argument constructor. |
| 4 | Receive the batch and ignore parameters. |
| 5 | Return a flat target for every candle. Paper equity stays at starting cash with zero fills. |

## Three-hour channel breakout

```python
from array import array

class Breakout:
    def signal(self, batch, params):
        candles = batch.candles
        signals = array("b")
        for i, candle in enumerate(candles):
            previous = candles[max(0, i - 3):i]
            if len(previous) < 3:
                signals.append(0)
            elif candle.close > max(bar.high for bar in previous):
                signals.append(1)
            elif candle.close < min(bar.low for bar in previous):
                signals.append(-1)
            else:
                signals.append(0)
        return signals
```

| Line | Purpose |
| --- | --- |
| 1 | Import the signal array type. |
| 3–4 | Define the strategy and its entry point. |
| 5–6 | Keep a reference to candles and allocate the output. |
| 7–8 | Walk candles and select up to three prior candles, excluding the current one. |
| 9–10 | Stay flat through the three-candle warmup. |
| 11–12 | Target long when the current close exceeds all three prior highs. |
| 13–14 | Target short when the close is below all three prior lows. |
| 15–16 | Target flat inside the channel, including equality at the boundary. |
| 17 | Return one decision for each completed candle. |

With prior highs 101, 103 and 102, a close of 104 gives `1`. A close of 103 gives no long signal.

## Funding-rate direction

```python
from array import array

class FundingDirection:
    def signal(self, batch, params):
        signals = array("b")
        events = iter(batch.funding)
        event = next(events, None)
        target = 0
        for candle in batch.candles:
            while event is not None and event.time_ms < candle.end_ms:
                target = (event.rate < 0) - (event.rate > 0)
                event = next(events, None)
            signals.append(target)
        return signals
```

| Line | Purpose |
| --- | --- |
| 1 | Import the signal array type. |
| 3–4 | Define the strategy and its entry point. |
| 5–7 | Allocate output and read the first archived funding event if present. |
| 8 | Stay flat until funding is observed. |
| 9–10 | At each candle, consume only events strictly before its end. |
| 11 | Map negative rates to long, positive rates to short and zero to flat. |
| 12 | Advance the event iterator. |
| 13–14 | Write the latest target per candle and return the vector. |

A synthetic positive rate of 0.0001 just before 02:00 gives a short target for the candle ending at 02:00. An event stamped exactly 02:00 first affects the next decision. The last observed rate persists until another event arrives. This is a directional example with price exposure. The single-leg replay cannot model a hedged spot/perpetual carry trade.
