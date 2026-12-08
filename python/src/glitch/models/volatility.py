"""Frozen offline benchmarks for one-minute arithmetic price variance."""

from __future__ import annotations

from collections import deque
from collections.abc import Iterator, Sequence
from dataclasses import dataclass
from decimal import Context, Decimal
from enum import StrEnum
from itertools import pairwise
from math import erfc, fsum, log, pi, sqrt
from statistics import mean, median

MINUTE_MS = 60_000
WINDOW = 60
DECAY = 0.94
PAIRED_LAG_MINUTES = 5
MIN_PAIRED_OBSERVATIONS = 30
NORMAL_95 = 1.959963984540054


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
    BIPOWER = "bipower_60@1"
    MINRV = "minrv_60@1"
    MEDRV = "medrv_60@1"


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
class LossComparison:
    mean_difference: float
    interval_95: tuple[float, float] | None = None
    dm_statistic: float | None = None
    p_value: float | None = None


@dataclass(frozen=True)
class PairedComparison:
    scored: int
    qlike: LossComparison
    mse: LossComparison


@dataclass(frozen=True)
class Benchmark:
    asset: Asset
    source: Source
    first_forecast_ms: int
    last_target_ms: int
    trials: tuple[Trial, Trial]
    evidence: str = "exploratory"
    paired: PairedComparison | None = None


def _changes(closes: Sequence[MinuteClose]) -> Iterator[tuple[int, float]]:
    context = Context(prec=50)
    for previous, current in pairwise(closes):
        if current.as_of_ms - previous.as_of_ms != MINUTE_MS:
            raise ValueError("closes must be contiguous and in chronological order")
        change = float(context.subtract(current.price, previous.price))
        yield current.as_of_ms, change


def forecasts(closes: Sequence[MinuteClose]) -> tuple[tuple[Forecast, Forecast], ...]:
    """Emit both forecasts at each minute boundary after a 60-return warm-up."""
    return _forecasts(closes, Estimator.EWMA)


def bipower_forecasts(closes: Sequence[MinuteClose]) -> tuple[tuple[Forecast, Forecast], ...]:
    """Emit the trailing RV control and rolling bipower forecast after 60 changes."""
    return _forecasts(closes, Estimator.BIPOWER)


def minrv_forecasts(closes: Sequence[MinuteClose]) -> tuple[tuple[Forecast, Forecast], ...]:
    """Emit the trailing RV control and MinRV after 60 changes."""
    return _forecasts(closes, Estimator.MINRV)


def medrv_forecasts(closes: Sequence[MinuteClose]) -> tuple[tuple[Forecast, Forecast], ...]:
    """Emit the trailing RV control and MedRV after 60 changes."""
    return _forecasts(closes, Estimator.MEDRV)


def _forecasts(closes: Sequence[MinuteClose], estimator: Estimator) -> tuple[tuple[Forecast, Forecast], ...]:
    window: deque[float] = deque(maxlen=WINDOW)
    result: list[tuple[Forecast, Forecast]] = []
    candidate: float | None = None
    for timestamp, change in _changes(closes):
        window.append(change)
        if len(window) < WINDOW:
            continue
        trailing = fsum(value * value for value in window) / WINDOW
        if estimator is Estimator.BIPOWER:
            candidate = (pi / 2) * (fsum(abs(left * right) for left, right in pairwise(window)) / (WINDOW - 1))
        elif estimator is Estimator.MINRV:
            minimum_squares = (min(abs(left), abs(right)) ** 2 for left, right in pairwise(window))
            candidate = (pi / (pi - 2)) * (fsum(minimum_squares) / (WINDOW - 1))
        elif estimator is Estimator.MEDRV:
            magnitudes = list(map(abs, window))
            triples = zip(magnitudes[:-2], magnitudes[1:-1], magnitudes[2:], strict=True)
            median_squares = (median(block) ** 2 for block in triples)
            candidate = (pi / (6 - 4 * sqrt(3) + pi)) * (fsum(median_squares) / (WINDOW - 2))
        else:
            candidate = trailing if candidate is None else DECAY * candidate + (1 - DECAY) * (change * change)
        result.append((Forecast(timestamp, Estimator.TRAILING, trailing), Forecast(timestamp, estimator, candidate)))
    return tuple(result)


def benchmark(asset: Asset, source: Source, closes: Sequence[MinuteClose]) -> Benchmark:
    """Compare EWMA to trailing RV on the squared price change in the following minute."""
    return _benchmark(asset, source, closes, Estimator.EWMA)


def benchmark_bipower(asset: Asset, source: Source, closes: Sequence[MinuteClose]) -> Benchmark:
    """Compare bipower to trailing RV on the squared price change in the following minute."""
    return _benchmark(asset, source, closes, Estimator.BIPOWER)


def benchmark_minrv(asset: Asset, source: Source, closes: Sequence[MinuteClose]) -> Benchmark:
    """Compare MinRV to trailing RV on the next squared minute change."""
    return _benchmark(asset, source, closes, Estimator.MINRV)


def benchmark_medrv(asset: Asset, source: Source, closes: Sequence[MinuteClose]) -> Benchmark:
    """Compare MedRV to trailing RV on the next squared minute change."""
    return _benchmark(asset, source, closes, Estimator.MEDRV)


def _benchmark(asset: Asset, source: Source, closes: Sequence[MinuteClose], estimator: Estimator) -> Benchmark:
    if not isinstance(asset, Asset) or not isinstance(source, Source):
        raise ValueError("asset and source must use the declared benchmark labels")
    if len(closes) < WINDOW + 2:
        raise ValueError("benchmark requires at least 62 completed minute closes")

    predictions = _forecasts(closes, estimator)[:-1]
    targets = _changes(closes[WINDOW:])
    trailing_qlike: list[float] = []
    candidate_qlike: list[float] = []
    trailing_mse: list[float] = []
    candidate_mse: list[float] = []
    qlike_differences: dict[int, float] = {}
    mse_differences: dict[int, float] = {}
    for minute, ((trailing, candidate), (_, change)) in enumerate(zip(predictions, targets, strict=True)):
        target = change * change
        if trailing.variance == 0 or candidate.variance == 0:
            continue
        trailing_qlike.append(log(trailing.variance) + target / trailing.variance)
        candidate_qlike.append(log(candidate.variance) + target / candidate.variance)
        trailing_mse.append((target - trailing.variance) ** 2)
        candidate_mse.append((target - candidate.variance) ** 2)
        qlike_differences[minute] = candidate_qlike[-1] - trailing_qlike[-1]
        mse_differences[minute] = candidate_mse[-1] - trailing_mse[-1]

    scored = len(qlike_differences)

    def trial(estimator: Estimator, column: int, qlike: list[float], mse: list[float]) -> Trial:
        return Trial(
            estimator=estimator,
            scored=scored,
            zero_variance=sum(pair[column].variance == 0 for pair in predictions),
            qlike=mean(qlike) if scored else None,
            mse=mean(mse) if scored else None,
        )

    paired = (
        PairedComparison(scored, _compare_losses(qlike_differences), _compare_losses(mse_differences))
        if scored
        else None
    )

    return Benchmark(
        asset,
        source,
        predictions[0][0].as_of_ms,
        closes[-1].as_of_ms,
        (
            trial(Estimator.TRAILING, 0, trailing_qlike, trailing_mse),
            trial(estimator, 1, candidate_qlike, candidate_mse),
        ),
        paired=paired,
    )


def _compare_losses(differences: dict[int, float]) -> LossComparison:
    average = mean(differences.values())
    count = len(differences)
    if count < MIN_PAIRED_OBSERVATIONS:
        return LossComparison(average)

    centered = {minute: value - average for minute, value in differences.items()}
    terms = [fsum(value * value for value in centered.values())]
    for lag in range(1, PAIRED_LAG_MINUTES + 1):
        weight = 1 - lag / (PAIRED_LAG_MINUTES + 1)
        terms.append(2 * weight * fsum(value * centered.get(minute - lag, 0.0) for minute, value in centered.items()))
    variance_sum = fsum(terms)
    if variance_sum <= 0:
        return LossComparison(average)

    standard_error = sqrt(variance_sum) / count
    margin = NORMAL_95 * standard_error
    statistic = average / standard_error
    return LossComparison(average, (average - margin, average + margin), statistic, erfc(abs(statistic) / sqrt(2)))
