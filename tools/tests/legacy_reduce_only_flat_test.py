"""A reduce-only exit cannot create exposure from a flat account."""

import os
import subprocess
from datetime import UTC, datetime
from decimal import Decimal
from importlib import import_module
from pathlib import Path

import pytest
from hypothesis import example, given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"


def exit_admission(quantity: int, side: str) -> str:
    retired_probe = os.environ.get("GLITCH_RETIRED_REDUCE_ONLY_PROBE")
    if retired_probe:
        result = subprocess.run(
            [retired_probe, str(quantity), side],
            capture_output=True,
            text=True,
            check=True,
        )
        return result.stdout.strip()

    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        risk = import_module("quant.risk")

    now = datetime(2026, 1, 1, tzinfo=UTC)
    price = Decimal(100)
    cash = Decimal(10_000)
    order = risk.Order("0x" + "0" * 32, "BTC", side, Decimal(quantity), price, reduce_only=True)
    limits = risk.RiskLimits(frozenset({"BTC"}), cash, cash, cash, cash, 10, 10, Decimal("0.01"))
    try:
        risk.check_order(
            order,
            risk.Instrument("BTC", 0),
            risk.Quote("BTC", price, price, now),
            risk.Account(cash, {}, (), {}, Decimal(0), now),
            limits,
            now=now,
        )
    except risk.RiskError as error:
        assert "reduce-only order must reduce an existing position" in str(error)
        return "reduce_only"
    return "accepted"


@settings(derandomize=True, database=None, max_examples=24, deadline=None)
@given(quantity=st.integers(1, 10), side=st.sampled_from(("buy", "sell")))
@example(quantity=1, side="sell")
def test_reduce_only_exit_cannot_create_exposure_from_flat(quantity: int, side: str) -> None:
    assert exit_admission(quantity, side) == "reduce_only"
