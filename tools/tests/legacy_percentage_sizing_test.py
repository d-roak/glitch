"""A percentage-sized buy must still respect the account's position cap."""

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


def account_admission(percent: int, cap: int) -> str:
    retired_probe = os.environ.get("GLITCH_RETIRED_SIZING_PROBE")
    if retired_probe:
        result = subprocess.run(
            [retired_probe, str(percent), str(cap)],
            capture_output=True,
            text=True,
            check=True,
        )
        return result.stdout.strip()

    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        risk = import_module("quant.risk")

    now = datetime(2026, 1, 1, tzinfo=UTC)
    # At 10,000 USDC equity and a 100 USDC mark, one percentage point equals one share.
    equity = Decimal(10_000)
    price = Decimal(100)
    order = risk.Order("0x" + "0" * 32, "BTC", "buy", Decimal(percent), price)
    limits = risk.RiskLimits(
        frozenset({"BTC"}),
        equity,
        Decimal(cap),
        equity,
        Decimal(100),
        10,
        10,
        Decimal("0.01"),
    )
    try:
        risk.check_order(
            order,
            risk.Instrument("BTC", 0),
            risk.Quote("BTC", price, price, now),
            risk.Account(equity, {}, (), {}, Decimal(0), now),
            limits,
            now=now,
        )
    except risk.RiskError as error:
        assert "projected position exceeds max_position_usd" in str(error)
        return "position_cap"
    return "accepted"


@settings(derandomize=True, database=None, max_examples=24, deadline=None)
@given(percent=st.integers(1, 50), excess=st.integers(0, 20))
@example(percent=1, excess=1)
def test_account_cap_applies_to_percentage_sizing(percent: int, excess: int) -> None:
    cap = percent * 100 - excess
    assert account_admission(percent, cap) == ("position_cap" if excess else "accepted")
