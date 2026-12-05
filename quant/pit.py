"""Point-in-time access to the validated historical candle and funding cache."""

from bisect import bisect_right
from collections.abc import Iterable, Iterator
from dataclasses import dataclass
from operator import attrgetter

from quant.data import Candle, Dataset, Funding, validate_dataset


@dataclass(frozen=True, slots=True)
class HistoricalRecord[T]:
    """An event from an offline cache with no observed receipt timestamp."""

    record: T
    source_ms: int

    @property
    def available_ms(self) -> int:
        return self.source_ms

    @property
    def received_ms(self) -> None:
        return None


@dataclass(frozen=True, slots=True)
class _History:
    coin: str
    interval: str
    candles: tuple[HistoricalRecord[Candle], ...]
    funding: tuple[HistoricalRecord[Funding], ...]


def _history(dataset: Dataset) -> _History:
    validate_dataset(dataset)
    return _History(
        dataset.coin,
        dataset.interval,
        tuple(HistoricalRecord(candle, candle.end_ms) for candle in dataset.candles),
        tuple(HistoricalRecord(event, event.time_ms) for event in dataset.funding),
    )


def _nonnegative(value: int, name: str) -> None:
    if type(value) is not int or value < 0:
        raise ValueError(f"{name} must be a nonnegative integer")


def _visible[T](rows: tuple[HistoricalRecord[T], ...], decision_ms: int) -> tuple[HistoricalRecord[T], ...]:
    return rows[: bisect_right(rows, decision_ms, key=attrgetter("available_ms"))]


class PitView:
    """Expose closed candles and funding events visible at one historical decision.

    Availability uses source event time because the cache provides no receipt
    timestamps. This view does not model live delivery latency.
    """

    __slots__ = ("_candles", "_coin", "_decision_ms", "_funding", "_interval")

    def __init__(self, dataset: Dataset, decision_ms: int) -> None:
        self._initialize(_history(dataset), decision_ms)

    def _initialize(self, history: _History, decision_ms: int) -> None:
        _nonnegative(decision_ms, "decision_ms")
        self._decision_ms = decision_ms
        self._coin = history.coin
        self._interval = history.interval
        self._candles = _visible(history.candles, decision_ms)
        self._funding = _visible(history.funding, decision_ms)

    @property
    def decision_ms(self) -> int:
        return self._decision_ms

    def candles(self, instrument: str, interval: str, n: int) -> tuple[HistoricalRecord[Candle], ...]:
        self._check_instrument(instrument)
        if interval != self._interval:
            raise ValueError("interval is unavailable in this dataset")
        _nonnegative(n, "lookback")
        return self._candles[max(0, len(self._candles) - n) :]

    def funding(self, instrument: str, n: int) -> tuple[HistoricalRecord[Funding], ...]:
        self._check_instrument(instrument)
        _nonnegative(n, "lookback")
        return self._funding[max(0, len(self._funding) - n) :]

    def _check_instrument(self, instrument: str) -> None:
        if instrument != self._coin:
            raise ValueError("instrument is unavailable in this dataset")


class PitBatch:
    """Validate the cache once and produce bounded views in caller order."""

    def __init__(self, dataset: Dataset, decision_points: Iterable[int]) -> None:
        self._decisions = tuple(decision_points)
        for decision_ms in self._decisions:
            _nonnegative(decision_ms, "decision_ms")
        self._history = _history(dataset)

    def __iter__(self) -> Iterator[PitView]:
        for decision_ms in self._decisions:
            view = PitView.__new__(PitView)
            view._initialize(self._history, decision_ms)
            yield view
