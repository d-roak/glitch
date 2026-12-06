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
@pytest.mark.parametrize("event_offset_ms", [0, 1], ids=["at-terminal-open", "after-terminal-open"])
@given(
    direction=st.sampled_from((1, -1)),
    rate_bps=st.sampled_from((*range(1, 101), *range(-1, -101, -1))),
    hours=st.integers(min_value=3, max_value=12),
    terminal_open_price=st.integers(min_value=80, max_value=120),
    terminal_close_move=st.integers(min_value=1, max_value=10),
)
def test_terminal_exit_charges_funding_only_while_position_is_open(
    event_offset_ms: int,
    direction: int,
    rate_bps: int,
    hours: int,
    terminal_open_price: int,
    terminal_close_move: int,
) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        data = import_module("quant.data")
        paper = import_module("quant.paper")

    entry_price = Decimal(100)
    exit_price = Decimal(terminal_open_price)
    terminal_close = exit_price + Decimal(terminal_close_move)
    zero = Decimal(0)
    rate = Decimal(rate_bps).scaleb(-4)
    terminal_open = (hours - 1) * HOUR_MS
    candles = tuple(
        data.Candle(
            hour * HOUR_MS, (hour + 1) * HOUR_MS, entry_price, entry_price, entry_price, entry_price, Decimal(1), 1
        )
        for hour in range(hours - 1)
    ) + (
        data.Candle(
            terminal_open, hours * HOUR_MS, exit_price, terminal_close, exit_price, terminal_close, Decimal(1), 1
        ),
    )
    funding = tuple(data.Funding(hour * HOUR_MS, zero, zero) for hour in range(hours - 1)) + (
        data.Funding(terminal_open + event_offset_ms, rate, zero),
    )
    result = paper.simulate(
        candles,
        funding,
        [float(direction)] * hours,
        sz_decimals=3,
        fee_bps=zero,
        slippage_bps=zero,
    )

    # A 25 USDC position opened at 100 has exactly 0.25 units throughout.
    quantity = Decimal("0.25")
    signed_quantity = quantity * direction
    expected_funding = signed_quantity * exit_price * rate if event_offset_ms == 0 else zero
    assert result.funding_paid == expected_funding
    entry, exit_trade = result.trades
    entry_side, exit_side = ("buy", "sell") if direction > 0 else ("sell", "buy")
    assert entry == paper.PaperTrade(HOUR_MS, entry_side, quantity, entry_price, zero, False)
    assert exit_trade == paper.PaperTrade(terminal_open, exit_side, quantity, exit_price, zero, True)
    assert result.equity[-1] == Decimal(100) + signed_quantity * (exit_price - entry_price) - expected_funding
