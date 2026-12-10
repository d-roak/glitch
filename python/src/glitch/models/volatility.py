"""Frozen offline benchmarks for one-minute arithmetic price variance."""

from __future__ import annotations

from collections import deque
from collections.abc import Callable, Iterator, Sequence
from dataclasses import dataclass
from decimal import Context, Decimal
from enum import StrEnum
from itertools import islice, pairwise
from math import erfc, exp, fsum, hypot, log, pi, sqrt
from statistics import mean, median, variance

MINUTE_MS = 60_000
WINDOW = 60
DECAY = 0.94
SEASONAL_PRIOR_COUNT = 60
PAIRED_LAG_MINUTES = 5
MIN_PAIRED_OBSERVATIONS = 30
NORMAL_95 = 1.959963984540054
GARMAN_KLASS_CLOSE_WEIGHT = 2 * log(2) - 1
YANG_ZHANG_CLOSE_WEIGHT = 0.34 / (1.34 + (WINDOW + 1) / (WINDOW - 1))
HAR_WINDOWS = (5, 60, 1440)
HAR_MIN_ROWS = 60
HAR_RANK_TOLERANCE = 1e-10
HAR_LOG_VARIANCE_MIN = log(60 * 1e-18**2)
HAR_LOG_VARIANCE_MAX = log(60 * 1e12**2)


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
    PARKINSON = "parkinson_arithmetic_60@1"
    GARMAN_KLASS = "garman_klass_arithmetic_60@1"
    ROGERS_SATCHELL = "rogers_satchell_arithmetic_60@1"
    YANG_ZHANG = "yang_zhang_arithmetic_60@1"
    HOURLY_SEASONALITY = "trailing_rv_60_utc_hour_shrink_60@1"
    PHASE_SEASONALITY = "trailing_rv_60_five_minute_phase_shrink_60@1"
    HAR = "har_log_rv_5_60_1440_expanding_60@1"


def _validate_price(price: Decimal) -> None:
    if (
        not isinstance(price, Decimal)
        or not price.is_finite()
        or not Decimal("1e-18") <= price <= Decimal("1e12")
        or Decimal(str(float(price))) != price
    ):
        raise ValueError("price must be a positive, bounded Decimal that round-trips through float")


@dataclass(frozen=True)
class MinuteClose:
    """A completed minute close, available at the given UTC timestamp."""

    as_of_ms: int
    price: Decimal

    def __post_init__(self) -> None:
        if type(self.as_of_ms) is not int or not 0 <= self.as_of_ms <= 2**53 or self.as_of_ms % MINUTE_MS:
            raise ValueError("as_of_ms must be a bounded UTC minute boundary")
        _validate_price(self.price)


@dataclass(frozen=True)
class MinuteRange(MinuteClose):
    """Close and extrema for the completed minute ending at as_of_ms."""

    high: Decimal
    low: Decimal

    def __post_init__(self) -> None:
        super().__post_init__()
        _validate_price(self.high)
        _validate_price(self.low)
        if not self.low <= self.price <= self.high:
            raise ValueError("range must satisfy low <= close <= high")


@dataclass(frozen=True)
class MinuteOHLC(MinuteRange):
    """Completed minute range with its observed opening price."""

    open: Decimal

    def __post_init__(self) -> None:
        super().__post_init__()
        _validate_price(self.open)
        if not self.low <= self.open <= self.high:
            raise ValueError("range must satisfy low <= open <= high")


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
    unavailable: int = 0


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


@dataclass(frozen=True)
class BenchmarkSuite:
    """Frozen estimator census and one report per candidate on a shared input."""

    declaration: tuple[Estimator, ...]
    comparisons: tuple[Benchmark, ...]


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


class _HarFit:
    """Update a four-column least-squares fit with Givens rotations."""

    def __init__(self) -> None:
        # The fifth column holds the rotated response.
        self.triangle = [[0.0] * 5 for _ in range(4)]
        self.count = 0

    def update(self, features: tuple[float, ...], target: float) -> None:
        row = [*features, target]
        self.count += 1
        for i, upper in enumerate(self.triangle):
            if row[i] == 0:
                continue
            length = hypot(upper[i], row[i])
            cosine, sine = upper[i] / length, row[i] / length
            upper[i] = length
            for j in range(i + 1, len(row)):
                upper[j], row[j] = cosine * upper[j] + sine * row[j], cosine * row[j] - sine * upper[j]

    def predict(self, features: tuple[float, ...]) -> float | None:
        if self.count < HAR_MIN_ROWS:
            return None
        tolerance = HAR_RANK_TOLERANCE * max(hypot(*(row[i] for row in self.triangle)) for i in range(4))
        coefficients = [0.0] * 4
        for i in reversed(range(4)):
            row = self.triangle[i]
            if row[i] <= tolerance:
                return None
            coefficients[i] = (row[4] - fsum(row[j] * coefficients[j] for j in range(i + 1, 4))) / row[i]
        return fsum(x * beta for x, beta in zip(features, coefficients, strict=True))


def har_forecasts(closes: Sequence[MinuteClose]) -> tuple[tuple[Forecast, Forecast | None], ...]:
    """Fit on revealed targets, then forecast the next squared minute change."""
    fit = _HarFit()
    squares: deque[float] = deque(maxlen=HAR_WINDOWS[-1])
    previous_features: tuple[float, ...] | None = None
    predictions: list[tuple[Forecast, Forecast | None]] = []
    for timestamp, change in _changes(closes):
        squared = change * change
        if previous_features is not None and squared > 0:
            fit.update(previous_features, log(squared))
        squares.append(squared)
        if len(squares) < WINDOW:
            continue
        trailing = fsum(islice(reversed(squares), WINDOW)) / WINDOW
        candidate = None
        if len(squares) == HAR_WINDOWS[-1]:
            short = fsum(islice(reversed(squares), HAR_WINDOWS[0])) / HAR_WINDOWS[0]
            long = fsum(squares) / HAR_WINDOWS[-1]
            if short > 0:
                previous_features = (1.0, log(short), log(trailing), log(long))
                prediction = fit.predict(previous_features)
                if prediction is not None and HAR_LOG_VARIANCE_MIN <= prediction <= HAR_LOG_VARIANCE_MAX:
                    candidate = Forecast(timestamp, Estimator.HAR, exp(prediction))
            else:
                previous_features = None
        predictions.append((Forecast(timestamp, Estimator.TRAILING, trailing), candidate))
    return tuple(predictions)


def hourly_seasonality_forecasts(closes: Sequence[MinuteClose]) -> tuple[tuple[Forecast, Forecast], ...]:
    """Scale trailing RV for the UTC hour of the next minute's endpoint."""
    return _seasonal_forecasts(closes, Estimator.HOURLY_SEASONALITY)


def phase_seasonality_forecasts(closes: Sequence[MinuteClose]) -> tuple[tuple[Forecast, Forecast], ...]:
    """Scale trailing RV for the next endpoint's minute modulo five."""
    return _seasonal_forecasts(closes, Estimator.PHASE_SEASONALITY)


def _seasonal_forecasts(closes: Sequence[MinuteClose], estimator: Estimator) -> tuple[tuple[Forecast, Forecast], ...]:
    hourly = estimator is Estimator.HOURLY_SEASONALITY

    def cell(minute: int) -> int:
        return (minute // 60) % 24 if hourly else minute % 5

    cells = 24 if hourly else 5
    counts = [0] * cells
    sums = [0.0] * cells
    pooled_sum = 0.0
    window: deque[float] = deque(maxlen=WINDOW)
    result: list[tuple[Forecast, Forecast]] = []
    for completed, (timestamp, change) in enumerate(_changes(closes), start=1):
        minute = timestamp // MINUTE_MS
        observed_cell = cell(minute)
        squared = change * change
        counts[observed_cell] += 1
        sums[observed_cell] += squared
        pooled_sum += squared
        window.append(squared)
        if completed < WINDOW:
            continue

        target_cell = cell(minute + 1)
        count = counts[target_cell]
        multiplier = 1.0
        if count and pooled_sum:
            relative_sigma = sqrt((sums[target_cell] / count) / (pooled_sum / completed))
            multiplier += (relative_sigma - 1) * (count / (count + SEASONAL_PRIOR_COUNT))
        trailing = fsum(window) / WINDOW
        result.append(
            (
                Forecast(timestamp, Estimator.TRAILING, trailing),
                Forecast(timestamp, estimator, trailing * multiplier**2),
            )
        )
    return tuple(result)


def parkinson_forecasts(bars: Sequence[MinuteRange]) -> tuple[tuple[Forecast, Forecast], ...]:
    """Pair trailing close RV with arithmetic Parkinson over the same 60 minutes."""
    return _range_forecasts(bars, Estimator.PARKINSON, _squared_range, WINDOW * 4 * log(2))


def garman_klass_forecasts(bars: Sequence[MinuteOHLC]) -> tuple[tuple[Forecast, Forecast], ...]:
    """Pair trailing close RV with arithmetic Garman–Klass over the same 60 minutes."""
    return _range_forecasts(bars, Estimator.GARMAN_KLASS, _garman_klass_variance, WINDOW)


def rogers_satchell_forecasts(bars: Sequence[MinuteOHLC]) -> tuple[tuple[Forecast, Forecast], ...]:
    """Pair trailing close RV with arithmetic Rogers–Satchell over the same 60 minutes."""
    return _range_forecasts(bars, Estimator.ROGERS_SATCHELL, _rogers_satchell_variance, WINDOW)


def yang_zhang_forecasts(bars: Sequence[MinuteOHLC]) -> tuple[tuple[Forecast, Forecast], ...]:
    """Pair trailing RV with arithmetic Yang–Zhang over 60 completed minutes."""
    context = Context(prec=50)
    squared_changes: deque[float] = deque(maxlen=WINDOW)
    opening_gaps: deque[float] = deque(maxlen=WINDOW)
    intrabar_changes: deque[float] = deque(maxlen=WINDOW)
    ranges: deque[float] = deque(maxlen=WINDOW)
    predictions: list[tuple[Forecast, Forecast]] = []
    for (timestamp, change), (previous, bar) in zip(_changes(bars), pairwise(bars), strict=True):
        squared_changes.append(change * change)
        opening_gaps.append(float(context.subtract(bar.open, previous.price)))
        intrabar_changes.append(float(context.subtract(bar.price, bar.open)))
        ranges.append(_rogers_satchell_variance(context, bar))
        if len(squared_changes) == WINDOW:
            candidate = (
                variance(opening_gaps)
                + YANG_ZHANG_CLOSE_WEIGHT * variance(intrabar_changes)
                + (1 - YANG_ZHANG_CLOSE_WEIGHT) * (fsum(ranges) / WINDOW)
            )
            predictions.append(
                (
                    Forecast(timestamp, Estimator.TRAILING, fsum(squared_changes) / WINDOW),
                    Forecast(timestamp, Estimator.YANG_ZHANG, candidate),
                )
            )
    return tuple(predictions)


def _squared_range(context: Context, bar: MinuteRange) -> float:
    return float(context.subtract(bar.high, bar.low)) ** 2


def _garman_klass_variance(context: Context, bar: MinuteOHLC) -> float:
    close_from_open = float(context.subtract(bar.price, bar.open))
    return 0.5 * _squared_range(context, bar) - GARMAN_KLASS_CLOSE_WEIGHT * close_from_open**2


def _rogers_satchell_variance(context: Context, bar: MinuteOHLC) -> float:
    high_from_open = float(context.subtract(bar.high, bar.open))
    high_from_close = float(context.subtract(bar.high, bar.price))
    low_from_open = float(context.subtract(bar.low, bar.open))
    low_from_close = float(context.subtract(bar.low, bar.price))
    return high_from_open * high_from_close + low_from_open * low_from_close


def _range_forecasts[Bar: MinuteRange](
    bars: Sequence[Bar],
    estimator: Estimator,
    contribution: Callable[[Context, Bar], float],
    divisor: float,
) -> tuple[tuple[Forecast, Forecast], ...]:
    context = Context(prec=50)
    squared_changes: deque[float] = deque(maxlen=WINDOW)
    contributions: deque[float] = deque(maxlen=WINDOW)
    predictions: list[tuple[Forecast, Forecast]] = []
    for (timestamp, change), bar in zip(_changes(bars), bars[1:], strict=True):
        contributions.append(contribution(context, bar))
        squared_changes.append(change * change)
        if len(squared_changes) == WINDOW:
            predictions.append(
                (
                    Forecast(timestamp, Estimator.TRAILING, fsum(squared_changes) / WINDOW),
                    Forecast(timestamp, estimator, fsum(contributions) / divisor),
                )
            )
    return tuple(predictions)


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


def benchmark_hourly_seasonality(asset: Asset, source: Source, closes: Sequence[MinuteClose]) -> Benchmark:
    """Score the frozen UTC hour scaler against its unscaled trailing RV control."""
    _validate_benchmark(asset, source, closes)
    return _score(asset, source, closes, Estimator.HOURLY_SEASONALITY, hourly_seasonality_forecasts(closes)[:-1])


def benchmark_phase_seasonality(asset: Asset, source: Source, closes: Sequence[MinuteClose]) -> Benchmark:
    """Score the frozen modulo-five scaler against its unscaled trailing RV control."""
    _validate_benchmark(asset, source, closes)
    return _score(asset, source, closes, Estimator.PHASE_SEASONALITY, phase_seasonality_forecasts(closes)[:-1])


def benchmark_parkinson(asset: Asset, source: Source, bars: Sequence[MinuteRange]) -> Benchmark:
    """Compare arithmetic Parkinson to trailing RV on the next squared minute change."""
    _validate_benchmark(asset, source, bars)
    return _score(asset, source, bars, Estimator.PARKINSON, parkinson_forecasts(bars)[:-1])


def benchmark_garman_klass(asset: Asset, source: Source, bars: Sequence[MinuteOHLC]) -> Benchmark:
    """Compare arithmetic Garman–Klass to trailing RV on the next squared minute change."""
    _validate_benchmark(asset, source, bars)
    return _score(asset, source, bars, Estimator.GARMAN_KLASS, garman_klass_forecasts(bars)[:-1])


def benchmark_rogers_satchell(asset: Asset, source: Source, bars: Sequence[MinuteOHLC]) -> Benchmark:
    """Compare arithmetic Rogers–Satchell to trailing RV on the next squared minute change."""
    _validate_benchmark(asset, source, bars)
    return _score(asset, source, bars, Estimator.ROGERS_SATCHELL, rogers_satchell_forecasts(bars)[:-1])


def benchmark_yang_zhang(asset: Asset, source: Source, bars: Sequence[MinuteOHLC]) -> Benchmark:
    """Compare arithmetic Yang–Zhang to trailing RV on the next squared minute change."""
    _validate_benchmark(asset, source, bars)
    return _score(asset, source, bars, Estimator.YANG_ZHANG, yang_zhang_forecasts(bars)[:-1])


def benchmark_har(asset: Asset, source: Source, closes: Sequence[MinuteClose]) -> Benchmark:
    """Score the frozen intraday HAR-RV adaptation on common forecast minutes."""
    _validate_benchmark(asset, source, closes)
    return _score(asset, source, closes, Estimator.HAR, har_forecasts(closes)[:-1])


_SUITE_CANDIDATES: tuple[tuple[Estimator, Callable[[Asset, Source, Sequence[MinuteOHLC]], Benchmark]], ...] = (
    (Estimator.EWMA, benchmark),
    (Estimator.BIPOWER, benchmark_bipower),
    (Estimator.MINRV, benchmark_minrv),
    (Estimator.MEDRV, benchmark_medrv),
    (Estimator.PARKINSON, benchmark_parkinson),
    (Estimator.GARMAN_KLASS, benchmark_garman_klass),
    (Estimator.ROGERS_SATCHELL, benchmark_rogers_satchell),
    (Estimator.YANG_ZHANG, benchmark_yang_zhang),
    (Estimator.HOURLY_SEASONALITY, benchmark_hourly_seasonality),
    (Estimator.PHASE_SEASONALITY, benchmark_phase_seasonality),
    (Estimator.HAR, benchmark_har),
)


def benchmark_suite(asset: Asset, source: Source, bars: Sequence[MinuteOHLC]) -> BenchmarkSuite:
    """Run every declared candidate on the same contiguous OHLC history."""
    completed = tuple(bars)
    if any(not isinstance(bar, MinuteOHLC) for bar in completed):
        raise ValueError("suite requires completed MinuteOHLC bars")

    declaration = (Estimator.TRAILING, *(estimator for estimator, _ in _SUITE_CANDIDATES))
    return BenchmarkSuite(declaration, tuple(run(asset, source, completed) for _, run in _SUITE_CANDIDATES))


def _validate_benchmark(asset: Asset, source: Source, closes: Sequence[MinuteClose]) -> None:
    if not isinstance(asset, Asset) or not isinstance(source, Source):
        raise ValueError("asset and source must use the declared benchmark labels")
    if len(closes) < WINDOW + 2:
        raise ValueError("benchmark requires at least 62 completed minute closes")


def _benchmark(asset: Asset, source: Source, closes: Sequence[MinuteClose], estimator: Estimator) -> Benchmark:
    _validate_benchmark(asset, source, closes)
    return _score(asset, source, closes, estimator, _forecasts(closes, estimator)[:-1])


def _score(
    asset: Asset,
    source: Source,
    closes: Sequence[MinuteClose],
    estimator: Estimator,
    predictions: Sequence[tuple[Forecast, Forecast | None]],
) -> Benchmark:
    targets = _changes(closes[WINDOW:])
    trailing_qlike: list[float] = []
    candidate_qlike: list[float] = []
    trailing_mse: list[float] = []
    candidate_mse: list[float] = []
    qlike_differences: dict[int, float] = {}
    mse_differences: dict[int, float] = {}
    for minute, ((trailing, candidate), (_, change)) in enumerate(zip(predictions, targets, strict=True)):
        target = change * change
        if candidate is None or trailing.variance == 0 or candidate.variance == 0:
            continue
        trailing_qlike.append(log(trailing.variance) + target / trailing.variance)
        candidate_qlike.append(log(candidate.variance) + target / candidate.variance)
        trailing_mse.append((target - trailing.variance) ** 2)
        candidate_mse.append((target - candidate.variance) ** 2)
        qlike_differences[minute] = candidate_qlike[-1] - trailing_qlike[-1]
        mse_differences[minute] = candidate_mse[-1] - trailing_mse[-1]

    scored = len(qlike_differences)

    def trial(estimator: Estimator, column: int, qlike: list[float], mse: list[float]) -> Trial:
        forecasts = [pair[column] for pair in predictions]
        return Trial(
            estimator=estimator,
            scored=scored,
            zero_variance=sum(forecast is not None and forecast.variance == 0 for forecast in forecasts),
            qlike=mean(qlike) if scored else None,
            mse=mean(mse) if scored else None,
            unavailable=sum(forecast is None for forecast in forecasts),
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
