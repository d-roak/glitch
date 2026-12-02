"""Completed BTC 3m EMA/VWAP signals and a read-only public preview."""

from __future__ import annotations

import time
from collections.abc import Sequence
from dataclasses import dataclass
from decimal import ROUND_HALF_EVEN, Context, Decimal, localcontext

from quant import data
from quant.data import Candle
from quant.public_http import public_request_budget

DAY_MS = 24 * data.HOUR_MS
STEP_MS = data.INTERVAL_MS["3m"]


@dataclass(frozen=True)
class Preview:
    completed_at_ms: int
    session_start_ms: int
    ema: Decimal
    session_vwap: Decimal | None
    direction: int
    entry: int


def _window(completed_at_ms: int) -> tuple[int, int]:
    if type(completed_at_ms) is not int or completed_at_ms <= 0 or completed_at_ms % STEP_MS:
        raise ValueError("Expected a positive, three-minute-aligned candle close")
    # At exactly midnight the most recently closed candle belongs to yesterday.
    session_start = (completed_at_ms - 1) // DAY_MS * DAY_MS
    if session_start < DAY_MS:
        raise ValueError("Expected a previous UTC session for EMA warmup")
    return session_start - DAY_MS, session_start


def _validate(candle: Candle, start: int) -> None:
    if data._integer(candle.start_ms, "start_ms") != start or data._integer(candle.end_ms, "end_ms") != start + STEP_MS:
        raise ValueError("Candle gap, duplicate, disorder, or incorrect interval")
    prices = tuple(data._decimal(value, "price") for value in (candle.open, candle.high, candle.low, candle.close))
    open_price, high, low, close = prices
    if min(prices) <= 0 or low > min(open_price, close) or high < max(open_price, close):
        raise ValueError("Expected positive consistent OHLC prices")
    if data._decimal(candle.volume, "volume") < 0:
        raise ValueError("Expected nonnegative candle volume")
    data._integer(candle.trades, "trades")


def assess(candles: Sequence[Candle], *, completed_at_ms: int) -> Preview:
    """Use only the previous UTC day and the latest completed bar's UTC session."""
    start, session = _window(completed_at_ms)
    expected = range(start, completed_at_ms, STEP_MS)
    if len(candles) != len(expected):
        raise ValueError("Incomplete or unexpected candle coverage")
    for candle, timestamp in zip(candles, expected, strict=True):
        _validate(candle, timestamp)

    with localcontext(Context(prec=50, rounding=ROUND_HALF_EVEN)):
        ema = candles[0].close
        volume = turnover = Decimal(0)
        direction: int | None = None
        previous: int | None = None
        for candle in candles:
            ema = (ema + candle.close) / 2
            if candle.start_ms < session:
                continue
            volume += candle.volume
            turnover += (candle.high + candle.low + candle.close) * candle.volume
            previous = direction
            weighted_ema = 3 * volume * ema
            direction = int(weighted_ema > turnover) - int(weighted_ema < turnover) if volume else None

        entry = direction if previous is not None and direction is not None and direction != previous else 0
        vwap = turnover / (3 * volume) if volume else None
        return Preview(completed_at_ms, session, ema, vwap, direction or 0, entry)


def public_preview(network: str) -> Preview:
    """Query one candle snapshot. No account data, credentials, or orders."""
    now_ms = time.time_ns() // 1_000_000
    cutoff = now_ms // STEP_MS * STEP_MS
    start, _ = _window(cutoff)
    request: dict[str, object] = {
        "type": "candleSnapshot",
        "req": {"coin": "BTC", "interval": "3m", "startTime": start, "endTime": cutoff - 1},
    }
    with public_request_budget(max_requests=1):
        rows = data._list(data._post(network, request))

    candles: list[Candle] = []
    for value in rows:
        row = data._object(value, "t T s i o h l c v n")
        if row["s"] != "BTC" or row["i"] != "3m":
            raise ValueError("Candle symbol or interval mismatch")
        candles.append(
            Candle(
                data._integer(row["t"], "t"),
                data._integer(row["T"], "T") + 1,
                data._decimal(row["o"], "o"),
                data._decimal(row["h"], "h"),
                data._decimal(row["l"], "l"),
                data._decimal(row["c"], "c"),
                data._decimal(row["v"], "v"),
                data._integer(row["n"], "n"),
            )
        )
    result = assess(candles, completed_at_ms=cutoff)
    checked_ms = time.time_ns() // 1_000_000
    if not now_ms <= checked_ms < cutoff + STEP_MS:
        raise ValueError("Public candle request crossed the next decision boundary or the clock moved backward")
    return result
