"""Frozen offline EMA(3) crossing diagnostic for issue #46."""

from __future__ import annotations

from dataclasses import dataclass
from decimal import ROUND_HALF_EVEN, Context, Decimal, localcontext
from typing import Literal

from quant.data import INTERVAL_MS, Dataset, validate_dataset

WINDOW_BARS = 30


@dataclass(frozen=True)
class Ema3Report:
    network: str
    coin: str
    as_of_ms: int
    window_start_ms: int
    previous_close: Decimal
    previous_ema: Decimal
    close: Decimal
    ema: Decimal
    signal: Literal["long", "short", "none"]
    live_eligible: Literal[False] = False


def evaluate_ema3(dataset: Dataset, *, as_of_ms: int) -> Ema3Report:
    """Compare the last two close/EMA pairs from one fixed historical window."""
    if type(as_of_ms) is not int:
        raise ValueError("EMA(3) cutoff must be an integer millisecond timestamp")
    if dataset.interval != "1m":
        raise ValueError("EMA(3) evaluation requires 1m candles")
    validate_dataset(dataset)
    step = INTERVAL_MS["1m"]
    window_start = as_of_ms - WINDOW_BARS * step
    if as_of_ms % step or window_start < dataset.start_ms or as_of_ms > dataset.end_ms:
        raise ValueError("EMA(3) cutoff must be minute-aligned and have a complete 30-bar historical window")
    offset = (window_start - dataset.start_ms) // step
    window = dataset.candles[offset : offset + WINDOW_BARS]

    with localcontext(Context(prec=50, rounding=ROUND_HALF_EVEN)):
        ema = window[0].close
        for candle in window[1:-1]:
            ema = (ema + candle.close) / 2
        previous_ema = ema
        close = window[-1].close
        ema = (previous_ema + close) / 2
    previous_close = window[-2].close
    signal: Literal["long", "short", "none"] = "none"
    if previous_close <= previous_ema and close > ema:
        signal = "long"
    elif previous_close >= previous_ema and close < ema:
        signal = "short"
    return Ema3Report(
        dataset.network, dataset.coin, as_of_ms, window_start, previous_close, previous_ema, close, ema, signal
    )
