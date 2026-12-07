"""Generated coverage for the archived backtest replacement."""

from dataclasses import replace
from decimal import Decimal
from importlib import import_module
from pathlib import Path
from types import ModuleType

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"


@pytest.fixture(scope="module")
def legacy_backtest() -> tuple[ModuleType, ModuleType]:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        return import_module("quant.backtest"), import_module("quant.backtest_test")


@pytest.mark.parametrize("invalid", ("close", "signal", "gap", "length"))
@settings(derandomize=True, database=None)
@given(magnitude=st.integers(min_value=1, max_value=1_000))
def test_replacement_requires_a_valid_aligned_history(
    legacy_backtest: tuple[ModuleType, ModuleType], magnitude: int, invalid: str
) -> None:
    engine, fixtures = legacy_backtest
    first, second = fixtures.candles([100, 110])
    signals = [1.0, 0.0]
    if invalid == "close":
        second = replace(second, close=-Decimal(magnitude))
        # Isolate close validation from the insolvency guard.
        signals[0] = 0.0
    elif invalid == "signal":
        signals[0] = float(1 + magnitude)
    elif invalid == "gap":
        second = replace(second, start_ms=second.start_ms + magnitude, end_ms=second.end_ms + magnitude)
    else:
        signals.extend([0.0] * magnitude)

    with pytest.raises(ValueError):
        engine.run_backtest((first, second), signals, periods_per_year=8_760, fee_bps=0, slippage_bps=0)


@settings(derandomize=True, database=None)
@given(price=st.integers(min_value=201, max_value=500), recovery=st.integers(min_value=1, max_value=100))
def test_replacement_rejects_insolvency_before_later_price_recovery(
    legacy_backtest: tuple[ModuleType, ModuleType], price: int, recovery: int
) -> None:
    engine, fixtures = legacy_backtest
    candles = fixtures.candles([100, price, recovery])
    with pytest.raises(ValueError, match="insolvent"):
        engine.run_backtest(candles, [-1.0, -1.0, 0.0], periods_per_year=8_760, fee_bps=0, slippage_bps=0)


@settings(derandomize=True, database=None)
@given(
    target_percent=st.integers(min_value=-100, max_value=100),
    price=st.integers(min_value=80, max_value=120),
    fee_bps=st.integers(min_value=0, max_value=100),
    slippage_bps=st.integers(min_value=0, max_value=100),
    funding_bps=st.integers(min_value=-200, max_value=200),
)
def test_replacement_one_interval_includes_costs_and_has_defined_metrics(
    legacy_backtest: tuple[ModuleType, ModuleType],
    target_percent: int,
    price: int,
    fee_bps: int,
    slippage_bps: int,
    funding_bps: int,
) -> None:
    engine, fixtures = legacy_backtest
    candles = fixtures.candles([100, price])
    target = Decimal(target_percent).scaleb(-2)
    funding = Decimal(funding_bps).scaleb(-4)
    cost = Decimal(fee_bps + slippage_bps).scaleb(-4)
    price_ratio = Decimal(price).scaleb(-2)
    expected = 1 + target * (price_ratio - 1 - funding) - abs(target) * (1 + price_ratio) * cost
    result = engine.run_backtest(
        candles,
        [float(target), 1.0],
        periods_per_year=8_760,
        fee_bps=fee_bps,
        slippage_bps=slippage_bps,
        funding_rates=[float(funding)],
    )
    assert result.equity[-1] == pytest.approx(float(expected))
    assert result.sharpe == 0
