"""Offline regression for a wall deadline while monotonic time is paused."""

from importlib import import_module
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
from typing import Never

import pytest
from hypothesis import example, given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"
NANOSECONDS = 1_000_000_000


@settings(derandomize=True, database=None, max_examples=24, deadline=None)
@given(budget=st.integers(min_value=1, max_value=3_600), overshoot=st.integers(min_value=0, max_value=3_600))
@example(budget=1, overshoot=0)
@example(budget=3_600, overshoot=3_600)
def test_wall_deadline_stops_capture_while_monotonic_clock_is_paused(budget: int, overshoot: int) -> None:
    elapsed = budget + overshoot
    initial_wall = 1_700_000_000 * NANOSECONDS
    observations = 0

    def wall_ns() -> int:
        nonlocal observations
        observations += 1
        # The first observations are the declaration and capture start.
        return initial_wall if observations <= 2 else initial_wall + elapsed * NANOSECONDS

    def reject_socket(*args: object, **kwargs: object) -> Never:
        raise AssertionError("A capture connection was attempted after the wall deadline")

    with TemporaryDirectory() as directory, pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        ticks = import_module("quant.ticks")
        clock = SimpleNamespace(monotonic=lambda: 0.0, monotonic_ns=lambda: 0, time_ns=wall_ns)
        patch.setattr(ticks, "time", clock)
        patch.setattr(ticks, "open_socket", reject_socket)
        summary = ticks.capture_ticks(Path(directory) / "capture", seconds=budget)

    assert summary["requested_seconds"] == budget
    assert summary["connection_attempts"] == 0
    assert summary["elapsed_seconds"] == 0
    assert summary["wall_elapsed_seconds"] == elapsed
    assert summary["wall_minus_monotonic_seconds"] == elapsed
    assert not summary["complete"]
