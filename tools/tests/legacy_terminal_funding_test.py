"""Regression coverage for the archived paper engine's terminal funding."""

from decimal import Decimal
from importlib import import_module
from pathlib import Path

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"
HOUR_MS = 3_600_000


@settings(derandomize=True, database=None)
@given(
    direction=st.sampled_from((1, -1)),
    terminal_event_at_open=st.booleans(),
    rate_bps=st.integers(min_value=1, max_value=100),
    hours=st.integers(min_value=3, max_value=12),
)
def test_terminal_exit_charges_funding_only_while_position_is_open(
    direction: int, terminal_event_at_open: bool, rate_bps: int, hours: int
) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        data = import_module("quant.data")
        paper = import_module("quant.paper")

    price = Decimal(100)
    zero = Decimal(0)
    rate = Decimal(rate_bps).scaleb(-4)
    terminal_open = (hours - 1) * HOUR_MS
    terminal_event = terminal_open + (0 if terminal_event_at_open else 1)
    candles = tuple(
        data.Candle(hour * HOUR_MS, (hour + 1) * HOUR_MS, price, price, price, price, Decimal(1), 1)
        for hour in range(hours)
    )
    funding = tuple(data.Funding(hour * HOUR_MS, zero, zero) for hour in range(hours - 1)) + (
        data.Funding(terminal_event, rate, zero),
    )
    result = paper.simulate(
        candles,
        funding,
        [float(direction)] * hours,
        sz_decimals=3,
        fee_bps=zero,
        slippage_bps=zero,
    )

    expected_funding = Decimal(direction * 25) * rate if terminal_event_at_open else zero
    assert result.funding_paid == expected_funding
    entry, exit_trade = result.trades
    assert (entry.quantity, exit_trade.quantity) == (Decimal("0.25"), Decimal("0.25"))
    assert exit_trade.reduce_only
    assert exit_trade.timestamp_ms == terminal_open
    assert result.equity[-1] == Decimal(100) - expected_funding
