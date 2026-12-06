"""Pure entry points for single-instrument signals."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Literal

from quant import candidates, published
from quant.data import Dataset, validate_dataset
from quant.ema_vwap_preview import DAY_MS, assess


@dataclass(frozen=True)
class Strategy:
    name: str
    interval: str
    coin: str | None = None
    coverage: Literal["series", "latest"] = "series"


@dataclass(frozen=True)
class Signal:
    completed_at_ms: int
    direction: float
    entry: int | None = None


_SESSION_MARKETS = {"btc_session_reversal": "BTC", "eth_session_reversal": "ETH"}
_EMA_VWAP = Strategy("ema_vwap_3", "3m", "BTC", "latest")
_STRATEGIES = {
    rule.name: rule
    for rule in (
        *(Strategy(name, "1h") for name in candidates.ALL_CANDIDATES),
        *(
            Strategy(name, "15m" if name == "reversal_15m" else "1h", _SESSION_MARKETS.get(name))
            for name in published.SOURCES
        ),
        _EMA_VWAP,
    )
}


def strategies() -> tuple[Strategy, ...]:
    return tuple(_STRATEGIES.values())


def evaluate(dataset: Dataset, name: str) -> tuple[Signal, ...]:
    rule = _STRATEGIES.get(name)
    if rule is None:
        raise ValueError(f"Unknown strategy: {name}")
    if dataset.interval != rule.interval:
        raise ValueError(f"{name} requires {rule.interval} candles")
    if rule.coin is not None and dataset.coin != rule.coin:
        raise ValueError(f"{name} requires {rule.coin}")

    if rule == _EMA_VWAP:
        validate_dataset(dataset)
        start = ((dataset.end_ms - 1) // DAY_MS - 1) * DAY_MS
        candles = tuple(bar for bar in dataset.candles if bar.start_ms >= start)
        result = assess(candles, completed_at_ms=dataset.end_ms)
        return (Signal(result.completed_at_ms, result.direction, result.entry),)
    if name in published.SOURCES:
        directions = published.signals_for(dataset, name)
    else:
        validate_dataset(dataset)
        directions = candidates.signals_for(dataset.candles, dataset.funding, name)
    return tuple(Signal(bar.end_ms, direction) for bar, direction in zip(dataset.candles, directions, strict=True))
