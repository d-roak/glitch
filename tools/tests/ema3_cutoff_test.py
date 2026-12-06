"""Regression coverage for the archived EMA(3) evaluator."""

from collections.abc import Callable
from decimal import Decimal
from importlib import import_module
from pathlib import Path
from types import ModuleType

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

MINUTE_MS = 60_000
HISTORY_MINUTES = 60


@pytest.fixture(scope="module")
def legacy_ema3() -> tuple[ModuleType, ModuleType]:
    archive = Path(__file__).resolve().parents[2] / "legacy"
    with pytest.MonkeyPatch.context() as imports:
        imports.syspath_prepend(str(archive))
        return import_module("quant.data"), import_module("quant.ema3")


@pytest.mark.parametrize(
    "noninteger",
    [float, Decimal, lambda cutoff: cutoff + 0.5],
    ids=["aligned-float", "aligned-decimal", "fractional-float"],
)
@settings(max_examples=31, derandomize=True, database=None)
@given(minute=st.integers(min_value=30, max_value=HISTORY_MINUTES))
def test_ema3_cutoff_requires_exact_integer(
    legacy_ema3: tuple[ModuleType, ModuleType],
    noninteger: Callable[[int], float | Decimal],
    minute: int,
) -> None:
    data, ema3 = legacy_ema3
    price = Decimal(100)
    zero = Decimal(0)
    candles = tuple(
        data.Candle(index * MINUTE_MS, (index + 1) * MINUTE_MS, price, price, price, price, zero, 0)
        for index in range(HISTORY_MINUTES)
    )
    end_ms = HISTORY_MINUTES * MINUTE_MS
    dataset = data.Dataset("testnet", "BTC", "1m", 0, end_ms, end_ms, candles, (data.Funding(0, zero, zero),))
    cutoff = minute * MINUTE_MS
    report = ema3.evaluate_ema3(dataset, as_of_ms=cutoff)
    assert report.window_start_ms == cutoff - 30 * MINUTE_MS

    invalid_cutoff = noninteger(cutoff)
    with pytest.raises((ValueError, TypeError)) as rejection:
        ema3.evaluate_ema3(dataset, as_of_ms=invalid_cutoff)
    assert type(rejection.value) is ValueError, f"cutoff {invalid_cutoff!r} reached slicing: {rejection.value}"
    assert str(rejection.value) == "EMA(3) cutoff must be an integer millisecond timestamp"
