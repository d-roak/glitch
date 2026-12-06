"""Regression coverage for insolvent controls in archived replication."""

from dataclasses import replace
from decimal import Decimal
from importlib import import_module
from pathlib import Path

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"


@pytest.mark.parametrize("control", ["long", "short"])
@settings(derandomize=True, database=None, max_examples=5, deadline=None)
@given(severity=st.integers(min_value=1, max_value=5))
def test_insolvent_control_preserves_candidate_results(control: str, severity: int) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        replication = import_module("quant.replication")
        fixtures = import_module("quant.experiment_test")

    sample = fixtures.dataset(1_000)
    if control == "short":
        prices = (Decimal(100 + index * severity) for index in range(len(sample.candles)))
        funding_rate = Decimal(0)
    else:
        prices = (Decimal(100) for _ in sample.candles)
        funding_rate = Decimal(40 + severity).scaleb(-3)
    sample = replace(
        sample,
        candles=tuple(
            replace(bar, open=price, high=price, low=price, close=price)
            for bar, price in zip(sample.candles, prices, strict=True)
        ),
        funding=tuple(replace(event, rate=funding_rate) for event in sample.funding),
    )

    trial = replication.evaluate_trial(sample, "alvarez_rsi5_hourly", sz_decimals=3)
    assert trial.base.return_pct == trial.stress.return_pct == trial.delay.return_pct == 0
    assert len(trial.blocks) == 5
    assert set(trial.control_errors) == {control}
    assert "insolvent" in trial.control_errors[control]
    assert trial.controls[control] is None
    assert all(result is not None for name, result in trial.controls.items() if name != control)
    assert not trial.passes
    assert any("30 full-period" in reason for reason in trial.reasons)
