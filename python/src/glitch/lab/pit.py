"""Engine-built views containing only observations visible at one decision."""

from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from decimal import Decimal
from types import MappingProxyType
from typing import Protocol

from glitch._native import pit_indices


def _timestamp(value: int) -> None:
    if type(value) is not int or not 0 <= value < 2**64:
        raise ValueError("timestamps must be unsigned 64-bit integers")


@dataclass(frozen=True, slots=True)
class Observation[T]:
    record: T
    source_ms: int
    received_ms: int | None
    available_ms: int

    def __post_init__(self) -> None:
        _timestamp(self.source_ms)
        _timestamp(self.available_ms)
        receipt = self.received_ms
        if receipt is not None:
            _timestamp(receipt)
            if not self.source_ms <= receipt <= self.available_ms:
                raise ValueError("receipt must follow source and precede availability")
        if self.source_ms > self.available_ms:
            raise ValueError("availability must follow source")


@dataclass(frozen=True, slots=True)
class Candle:
    start_ms: int
    end_ms: int
    open: Decimal
    high: Decimal
    low: Decimal
    close: Decimal


@dataclass(frozen=True, slots=True)
class Funding:
    rate: Decimal


@dataclass(frozen=True, slots=True)
class Quote:
    price: Decimal
    size: Decimal


@dataclass(frozen=True, slots=True)
class Book:
    bids: tuple[Quote, ...]
    asks: tuple[Quote, ...]


@dataclass(frozen=True, slots=True)
class Trade:
    price: Decimal
    size: Decimal


@dataclass(frozen=True, slots=True)
class Static:
    condition_id: str
    rule_hash: str
    strike: Decimal
    strike_authoritative: bool
    fee_bps: Decimal


def _tail[T](rows: tuple[T, ...], n: int) -> tuple[T, ...]:
    _timestamp(n)
    return rows[max(0, len(rows) - n) :]


class PitView(Protocol):
    """The decision data supplied by the offline research engine."""

    @property
    def decision_ms(self) -> int: ...

    def candles(self, instrument: str, interval: str, n: int) -> tuple[Observation[Candle], ...]: ...

    def funding(self, instrument: str, n: int) -> tuple[Observation[Funding], ...]: ...

    def book(self, token: str) -> Observation[Book] | None: ...

    def trades(self, token: str, since_ms: int) -> tuple[Observation[Trade], ...]: ...

    def static(self, name: str) -> Observation[Static] | None: ...


@dataclass(frozen=True, slots=True)
class _Snapshot:
    decision_ms: int
    _candles: Mapping[tuple[str, str], tuple[Observation[Candle], ...]]
    _funding: Mapping[str, tuple[Observation[Funding], ...]]
    _books: Mapping[str, tuple[Observation[Book], ...]]
    _trades: Mapping[str, tuple[Observation[Trade], ...]]
    _static: Mapping[str, tuple[Observation[Static], ...]]

    def candles(self, instrument: str, interval: str, n: int) -> tuple[Observation[Candle], ...]:
        return _tail(self._candles.get((instrument, interval), ()), n)

    def funding(self, instrument: str, n: int) -> tuple[Observation[Funding], ...]:
        return _tail(self._funding.get(instrument, ()), n)

    def book(self, token: str) -> Observation[Book] | None:
        rows = self._books.get(token, ())
        return rows[-1] if rows else None

    def trades(self, token: str, since_ms: int) -> tuple[Observation[Trade], ...]:
        _timestamp(since_ms)
        return tuple(row for row in self._trades.get(token, ()) if row.source_ms >= since_ms)

    def static(self, name: str) -> Observation[Static] | None:
        rows = self._static.get(name, ())
        return rows[-1] if rows else None


def _visible[K, T](
    streams: Mapping[K, Sequence[Observation[T]]], decision_ms: int, kind: str, cutoff: int = 0
) -> Mapping[K, tuple[Observation[T], ...]]:
    visible = {}
    for key, observations in streams.items():
        rows = tuple(observations)
        times = [(row.source_ms, row.received_ms, row.available_ms) for row in rows]
        indices = pit_indices(times, decision_ms, kind, cutoff)
        visible[key] = tuple(rows[index] for index in indices)
    return MappingProxyType(visible)


def build_view(
    *,
    decision_ms: int,
    next_open_ms: int,
    latency_ms: int,
    candles: Mapping[tuple[str, str], Sequence[Observation[Candle]]],
    funding: Mapping[str, Sequence[Observation[Funding]]],
    books: Mapping[str, Sequence[Observation[Book]]],
    trades: Mapping[str, Sequence[Observation[Trade]]],
    static: Mapping[str, Sequence[Observation[Static]]],
) -> PitView:
    """Select visible observations in Rust before giving a technique its view.

    For historical sources, receipt may be unknown. Book latency checks require
    a known receipt. Candle source time marks the close, and trade lookbacks
    include events exactly at the requested source time.
    """
    for timestamp in (decision_ms, next_open_ms, latency_ms):
        _timestamp(timestamp)
    if next_open_ms < decision_ms:
        raise ValueError("next open cannot precede the decision")
    if any(row.record.end_ms != row.source_ms for rows in candles.values() for row in rows):
        raise ValueError("candle source time must match its close")
    return _Snapshot(
        decision_ms,
        _visible(candles, decision_ms, "candle"),
        _visible(funding, decision_ms, "funding", next_open_ms),
        _visible(books, decision_ms, "book", latency_ms),
        _visible(trades, decision_ms, "trade"),
        _visible(static, decision_ms, "static"),
    )
