from __future__ import annotations

import pytest

from quant.backtest_test import candles
from quant.strategy import chronological_split, moving_average_signals


def test_moving_average_has_warmup_and_uses_only_available_closes() -> None:
    bars = candles([1, 2, 3, 2, 1])
    assert moving_average_signals(bars, fast_window=1, slow_window=3) == (0, 0, 1, -1, -1)


def test_future_changes_do_not_change_past_signals() -> None:
    original = moving_average_signals(candles([1, 2, 3, 4]), fast_window=1, slow_window=2)
    changed = moving_average_signals(candles([1, 2, 3, 100]), fast_window=1, slow_window=2)
    assert original[:3] == changed[:3]


@pytest.mark.parametrize("fast,slow", [(0, 2), (2, 2), (3, 2), (1, 10)])
def test_rejects_invalid_windows(fast: int, slow: int) -> None:
    with pytest.raises(ValueError, match="window"):
        moving_average_signals(candles([1, 2, 3]), fast_window=fast, slow_window=slow)


def test_split_has_no_overlap() -> None:
    bars = candles([1, 2, 3, 4, 5, 6])
    train, holdout = chronological_split(bars, train_fraction=0.5)
    assert (train, holdout) == (bars[:3], bars[3:])


@pytest.mark.parametrize("fraction", [0, 1, float("nan"), 0.01])
def test_rejects_empty_or_undersized_partition(fraction: float) -> None:
    with pytest.raises(ValueError, match="train_fraction|at least 2"):
        chronological_split(candles([1, 2, 3, 4]), train_fraction=fraction)
