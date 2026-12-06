"""Regression coverage for independent fee stress in archived holdouts."""

from dataclasses import replace
from decimal import Decimal
from importlib import import_module
from pathlib import Path

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"


@settings(derandomize=True, database=None, max_examples=24, deadline=None)
@given(
    market_fee=st.one_of(
        st.tuples(st.just("BTC"), st.integers(min_value=10, max_value=150)),
        st.tuples(st.just("xyz:GOLD"), st.integers(min_value=90, max_value=150)),
    )
)
def test_holdout_reports_independent_fee_stress(market_fee: tuple[str, int]) -> None:
    coin, fee_tenths = market_fee
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        experiment = import_module("quant.experiment")
        fixtures = import_module("quant.experiment_test")

    original = fixtures.dataset()
    candles = tuple(
        replace(bar, open=price, close=price, high=price + 1, low=price - 1)
        for bar, price in zip(
            original.candles,
            (Decimal(100) + Decimal(index).scaleb(-1) for index in range(len(original.candles))),
            strict=True,
        )
    )
    fee_bps = Decimal(fee_tenths).scaleb(-1)
    report = experiment.evaluate(replace(original, coin=coin, candles=candles), sz_decimals=3, fee_bps=fee_bps)

    multiplier, minimum = (3, 27) if coin == "xyz:GOLD" else (2, 9)
    assert Decimal(report["fee_stress_bps_per_fill"]) == max(fee_bps * multiplier, minimum)
    base = report["holdout"]
    stress = report["fee_stressed_holdout"]
    assert Decimal(stress["fees_usdc"]) > Decimal(base["fees_usdc"])
    assert Decimal(stress["ending_usdc"]) < Decimal(base["ending_usdc"])
