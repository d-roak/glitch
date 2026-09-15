"""Fixed research signals; parameters are declared before evaluating returns."""

from __future__ import annotations

from collections import deque
from collections.abc import Sequence
from decimal import Decimal

from quant.data import HOUR_MS, Candle, Funding
from quant.experiment import CANDIDATES, candidate_signals

ALL_CANDIDATES = CANDIDATES + (
    "breakout_24_12",
    "breakout_72_24",
    "breakout_168_48",
    "trend_filter_24_96",
    "momentum_24_1pct",
    "momentum_72_2pct",
    "zscore_48_2",
    "zscore_168_2",
    "funding_carry_24",
)
D = Decimal


def _breakout(candles: Sequence[Candle], entry: int, exit_window: int) -> tuple[float, ...]:
    signals: list[float] = []
    position = 0.0
    for i, candle in enumerate(candles):
        if i < entry:
            signals.append(0.0)
            continue
        entry_bars, exit_bars = candles[i - entry : i], candles[i - exit_window : i]
        if position > 0 and candle.close < min(bar.low for bar in exit_bars):
            position = 0.0
        elif position < 0 and candle.close > max(bar.high for bar in exit_bars):
            position = 0.0
        if position == 0:
            if candle.close > max(bar.high for bar in entry_bars):
                position = 1.0
            elif candle.close < min(bar.low for bar in entry_bars):
                position = -1.0
        signals.append(position)
    return tuple(signals)


def _zscore(candles: Sequence[Candle], window: int) -> tuple[float, ...]:
    signals: list[float] = []
    position = 0.0
    for i, candle in enumerate(candles):
        if i + 1 < window:
            signals.append(0.0)
            continue
        closes = [bar.close for bar in candles[i + 1 - window : i + 1]]
        average = sum(closes, D(0)) / window
        standard_deviation = (sum(((close - average) ** 2 for close in closes), D(0)) / window).sqrt()
        deviation = candle.close - average
        if standard_deviation == 0 or position > 0 and deviation >= 0 or position < 0 and deviation <= 0:
            position = 0.0
        if position == 0 and standard_deviation > 0:
            if deviation > 2 * standard_deviation:
                position = -1.0
            elif deviation < -2 * standard_deviation:
                position = 1.0
        signals.append(position)
    return tuple(signals)


def _carry(candles: Sequence[Candle], funding: Sequence[Funding]) -> tuple[float, ...]:
    if any(not event.rate.is_finite() for event in funding):
        raise ValueError("funding rates must be finite")
    if any(
        right.time_ms // HOUR_MS != left.time_ms // HOUR_MS + 1
        for left, right in zip(funding, funding[1:], strict=False)
    ):
        raise ValueError("funding must contain one chronologically ordered event per consecutive hour")
    signals: list[float] = []
    observed: deque[Funding] = deque(maxlen=24)
    cursor = 0
    for candle in candles:
        # Rates at the next open are not available when this close signal is formed.
        while cursor < len(funding) and funding[cursor].time_ms < candle.end_ms:
            observed.append(funding[cursor])
            cursor += 1
        if len(observed) < 24 or observed[-1].time_ms // HOUR_MS != (candle.end_ms - 1) // HOUR_MS:
            signals.append(0.0)
            continue
        average = sum((event.rate for event in observed), D(0)) / 24
        signals.append(-1.0 if average > D("0.00001") else 1.0 if average < D("-0.00001") else 0.0)
    return tuple(signals)


def signals_for(candles: Sequence[Candle], funding: Sequence[Funding], candidate: str) -> tuple[float, ...]:
    """Return close-time directions for next-open execution on validated hourly bars.

    Channels exclude the current bar; rolling averages and z-scores include its
    close. Z-scores use population standard deviation. Signals are flat during
    warmup. Carry follows past funding, has unhedged price risk and is not arbitrage.
    """
    if candidate not in ALL_CANDIDATES:
        raise ValueError(f"candidate must be one of {', '.join(ALL_CANDIDATES)}")
    if candidate in CANDIDATES:
        return candidate_signals(candles, candidate)
    if any(not bar.close.is_finite() or bar.close <= 0 for bar in candles):
        raise ValueError("candle closes must be finite and positive")
    if candidate.startswith("breakout_"):
        _, entry, exit_window = candidate.split("_")
        return _breakout(candles, int(entry), int(exit_window))
    if candidate.startswith("zscore_"):
        return _zscore(candles, int(candidate.split("_")[1]))
    if candidate == "funding_carry_24":
        return _carry(candles, funding)
    signals: list[float] = []
    if candidate == "trend_filter_24_96":
        window, threshold, warmup = 96, D("0.005"), 95
    else:
        window, threshold = (24, D("0.01")) if candidate == "momentum_24_1pct" else (72, D("0.02"))
        warmup = window
    for i, candle in enumerate(candles):
        if i < warmup:
            signals.append(0.0)
            continue
        if candidate == "trend_filter_24_96":
            fast = sum((bar.close for bar in candles[i - 23 : i + 1]), D(0)) / 24
            slow = sum((bar.close for bar in candles[i - 95 : i + 1]), D(0)) / 96
            relative = fast / slow - 1
        else:
            relative = candle.close / candles[i - window].close - 1
        signals.append(1.0 if relative > threshold else -1.0 if relative < -threshold else 0.0)
    return tuple(signals)
