"""Causal baseline signals and a chronological research split."""

from __future__ import annotations

from collections.abc import Sequence
from math import isfinite

from quant.backtest import validate_candles
from quant.data import Candle


def moving_average_signals(candles: Sequence[Candle], *, fast_window: int, slow_window: int) -> tuple[float, ...]:
    """Long when the fast mean exceeds the slow mean; short below; otherwise flat."""
    validate_candles(candles)
    if (
        isinstance(fast_window, bool)
        or isinstance(slow_window, bool)
        or not isinstance(fast_window, int)
        or not isinstance(slow_window, int)
        or not 1 <= fast_window < slow_window <= len(candles)
    ):
        raise ValueError("expected integer windows: 1 <= fast_window < slow_window <= candle count")
    closes = [candle.close for candle in candles]
    signals: list[float] = []
    for i in range(len(closes)):
        if i + 1 < slow_window:
            signals.append(0.0)
            continue
        fast = sum(closes[i + 1 - fast_window : i + 1]) / fast_window
        slow = sum(closes[i + 1 - slow_window : i + 1]) / slow_window
        signals.append(1.0 if fast > slow else -1.0 if fast < slow else 0.0)
    return tuple(signals)


def chronological_split(
    candles: Sequence[Candle], *, train_fraction: float = 0.7
) -> tuple[tuple[Candle, ...], tuple[Candle, ...]]:
    """Reserve a later, disjoint holdout; both partitions need a holding interval."""
    validate_candles(candles)
    if not isfinite(train_fraction) or not 0 < train_fraction < 1:
        raise ValueError("expected train_fraction strictly between 0 and 1")
    split = int(len(candles) * train_fraction)
    if split < 2 or len(candles) - split < 2:
        raise ValueError("expected at least 2 candles in each chronological partition")
    return tuple(candles[:split]), tuple(candles[split:])
