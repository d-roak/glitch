"""Research technique contracts and a host-side batch causality diagnostic."""

from __future__ import annotations

from array import array
from collections.abc import Callable
from dataclasses import dataclass
from random import Random
from typing import Protocol


class Signal[Batch, Params](Protocol):
    """Return one signed-byte target direction for each batch decision."""

    def signal(self, batch: Batch, params: Params, /) -> array[int]: ...


class Callback[View, Params, Intent](Protocol):
    def on_event(self, view: View, params: Params, /) -> Intent: ...


class Filter[View, Params, Intent](Protocol):
    def allows(self, view: View, params: Params, intent: Intent, /) -> bool: ...


class Sizer[View, Params, Intent, SizedIntent](Protocol):
    def size(self, view: View, params: Params, intent: Intent, /) -> SizedIntent: ...


class Executor[View, Params, SizedIntent, Plan](Protocol):
    """Produce a research execution plan for the host to interpret."""

    def plan(self, view: View, params: Params, intent: SizedIntent, /) -> Plan: ...


class Guard[View, Params, Plan](Protocol):
    def allows(self, view: View, params: Params, plan: Plan, /) -> bool: ...


@dataclass(frozen=True, slots=True)
class CausalityFailure:
    index: int
    probe: str
    baseline: int
    observed: int


@dataclass(frozen=True, slots=True)
class CausalityReport:
    """Selected decision positions and the first mismatch, if any."""

    positions: tuple[int, ...]
    failure: CausalityFailure | None


def _directions[Batch](run: Callable[[Batch], array[int]], batch: Batch, size: int) -> tuple[int, ...]:
    values = run(batch)
    if (
        not isinstance(values, array)
        or values.typecode != "b"
        or len(values) != size
        or any(value not in (-1, 0, 1) for value in values)
    ):
        raise ValueError("Expected one signed-byte direction per bar, in {-1, 0, 1}")
    return tuple(values)


def check_batch_causality[Batch](
    batch: Batch,
    *,
    size: int,
    run: Callable[[Batch], array[int]],
    prefix: Callable[[int], Batch],
    alter_future: Callable[[int], Batch],
    seed: int,
) -> CausalityReport:
    """Compare decisions with probes built by the trusted dataset owner.

    Both factories receive an exclusive cutoff. The prefix ends there.
    The full-length perturbation preserves everything visible at the cutoff
    and changes all future data, if present. The owner supplies fresh,
    deterministic evaluations and enforces isolation. This diagnostic grants no study eligibility.
    """
    if type(size) is not int or size < 1:
        raise ValueError("Expected at least one decision")
    if type(seed) is not int:
        raise ValueError("Expected an integer seed")

    baseline = _directions(run, batch, size)
    if size <= 64:
        positions = tuple(range(size))
    else:
        positions = (0, *sorted(Random(seed).sample(range(1, size - 1), 62)), size - 1)

    for index in positions:
        stop = index + 1
        truncated = _directions(run, prefix(stop), stop)[index]
        if truncated != baseline[index]:
            return CausalityReport(positions, CausalityFailure(index, "prefix", baseline[index], truncated))
        altered = _directions(run, alter_future(stop), size)[index]
        if altered != baseline[index]:
            return CausalityReport(positions, CausalityFailure(index, "future", baseline[index], altered))
    return CausalityReport(positions, None)
