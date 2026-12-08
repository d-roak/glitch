"""Frozen offline benchmarks for one-minute arithmetic price variance."""

from __future__ import annotations

from collections import deque
from collections.abc import Iterator, Sequence
from dataclasses import dataclass
from decimal import Context, Decimal
from enum import StrEnum
from math import fsum, log, sqrt
from statistics import mean

MINUTE_MS = 60_000
WINDOW = 60
DECAY = 0.94


class Asset(StrEnum):
    BTC = "BTC"
    ETH = "ETH"
    SOL = "SOL"


class Source(StrEnum):
    SYNTHETIC = "synthetic"
    HYPERLIQUID = "hyperliquid_settlement_proxy"


class Estimator(StrEnum):
    TRAILING = "trailing_rv_60@1"
    EWMA = "ewma_094_seed_60@1"


@dataclass(frozen=True)
class MinuteClose:
    """A completed minute close, available at the given UTC timestamp."""

    as_of_ms: int
    price: Decimal

    def __post_init__(self) -> None:
        if type(self.as_of_ms) is not int or not 0 <= self.as_of_ms <= 2**53 or self.as_of_ms % MINUTE_MS:
            raise ValueError("as_of_ms must be a bounded UTC minute boundary")
        if (
            not isinstance(self.price, Decimal)
            or not self.price.is_finite()
            or not Decimal("1e-18") <= self.price <= Decimal("1e12")
            or Decimal(str(float(self.price))) != self.price
        ):
            raise ValueError("price must be a positive, bounded Decimal that round-trips through float")


@dataclass(frozen=True)
class Forecast:
    as_of_ms: int
    estimator: Estimator
    variance: float

    @property
    def sigma(self) -> Decimal | None:
        """Price units / sqrt(second), or None outside the scenario input domain."""
        value = sqrt(self.variance / 60)
        sigma = Decimal(str(value))
        if not Decimal("1e-18") <= sigma <= Decimal("1e12"):
            return None
        if float(sigma) != value:
            raise ValueError("sigma must round-trip through Decimal")
        return sigma


@dataclass(frozen=True)
class Trial:
    estimator: Estimator
    scored: int
    zero_variance: int
    qlike: float | None
    mse: float | None


@dataclass(frozen=True)
class Benchmark:
    asset: Asset
    source: Source
    first_forecast_ms: int
    last_target_ms: int
    trials: tuple[Trial, Trial]
    evidence: str = "exploratory"


def _squared_changes(closes: Sequence[MinuteClose]) -> Iterator[tuple[int, float]]:
    context = Context(prec=50)
    for previous, current in zip(closes, closes[1:], strict=False):
        if current.as_of_ms - previous.as_of_ms != MINUTE_MS:
            raise ValueError("closes must be contiguous and in chronological order")
        change = float(context.subtract(current.price, previous.price))
        yield current.as_of_ms, change * change


def forecasts(closes: Sequence[MinuteClose]) -> tuple[tuple[Forecast, Forecast], ...]:
    """Emit both forecasts at each minute boundary after a 60-return warm-up."""
    window: deque[float] = deque(maxlen=WINDOW)
    result: list[tuple[Forecast, Forecast]] = []
    ewma: float | None = None
    for timestamp, squared_change in _squared_changes(closes):
        window.append(squared_change)
        if len(window) < WINDOW:
            continue
        trailing = fsum(window) / WINDOW
        ewma = trailing if ewma is None else DECAY * ewma + (1 - DECAY) * squared_change
        result.append((Forecast(timestamp, Estimator.TRAILING, trailing), Forecast(timestamp, Estimator.EWMA, ewma)))
    return tuple(result)


def benchmark(asset: Asset, source: Source, closes: Sequence[MinuteClose]) -> Benchmark:
    """Score paired forecasts on the squared price change in the following minute."""
    if not isinstance(asset, Asset) or not isinstance(source, Source):
        raise ValueError("asset and source must use the declared benchmark labels")
    if len(closes) < WINDOW + 2:
        raise ValueError("benchmark requires at least 62 completed minute closes")

    predictions = forecasts(closes)
    targets = _squared_changes(closes[WINDOW:])
    complete_pairs = [
        (trailing.variance, ewma.variance, target)
        for (trailing, ewma), (_, target) in zip(predictions[:-1], targets, strict=True)
        if trailing.variance > 0 and ewma.variance > 0
    ]
    scored = len(complete_pairs)

    def trial(estimator: Estimator, column: int) -> Trial:
        return Trial(
            estimator=estimator,
            scored=scored,
            zero_variance=sum(pair[column].variance == 0 for pair in predictions[:-1]),
            qlike=mean(log(row[column]) + row[2] / row[column] for row in complete_pairs) if scored else None,
            mse=mean((row[2] - row[column]) ** 2 for row in complete_pairs) if scored else None,
        )

    return Benchmark(
        asset,
        source,
        predictions[0][0].as_of_ms,
        closes[-1].as_of_ms,
        (trial(Estimator.TRAILING, 0), trial(Estimator.EWMA, 1)),
    )
