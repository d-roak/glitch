"""Replay archived fill accounting across the tracker replacement in issue #15."""

from datetime import UTC, datetime, timedelta
from decimal import Decimal
from importlib import import_module
from pathlib import Path
from runpy import run_path

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

ROOT = Path(__file__).resolve().parents[2]
START = datetime(2026, 1, 1, tzinfo=UTC)
FEE = Decimal("0.01")


class Accounting:
    """Project the two historical APIs onto the same quantity and P&L values."""

    def __init__(self) -> None:
        tracker = ROOT / "risk/pnl_tracker.py"
        self.retired = tracker.is_file()
        if self.retired:
            source = run_path(str(tracker))
            self.ledger = source["PnLTracker"]()
            self.fill = source["Fill"]
        else:
            with pytest.MonkeyPatch.context() as patch:
                patch.syspath_prepend(str(ROOT / "legacy"))
                risk = import_module("quant.risk")
            self.ledger = risk.Ledger()
            self.fill = risk.Fill

    def record(self, fill_id: str, side: str, quantity: int, price: int, stamp: datetime) -> None:
        amount = Decimal(quantity)
        unit_price = Decimal(price)
        if self.retired:
            fill = self.fill(fill_id, "synthetic", "BTC", side, amount, unit_price, FEE, stamp)
        else:
            fill = self.fill(fill_id, "BTC", side, amount, unit_price, FEE, stamp)
        self.ledger.record_fill(fill)

    def position(self) -> tuple[Decimal, Decimal]:
        position = self.ledger.positions["BTC"]
        quantity = position.net_qty if self.retired else position.quantity
        return Decimal(quantity), Decimal(position.realized_pnl)

    def daily_pnl(self, stamp: datetime) -> Decimal:
        return Decimal(self.ledger.daily_pnl if self.retired else self.ledger.daily_pnl(stamp))


@settings(derandomize=True, database=None, max_examples=24)
@given(quantity=st.integers(1, 1_000), price=st.integers(1, 10_000))
def test_duplicate_fill_leaves_quantity_and_fees_unchanged(quantity: int, price: int) -> None:
    accounting = Accounting()
    accounting.record("same", "buy", quantity, price, START)
    assert accounting.position() == (Decimal(quantity), -FEE)
    accounting.record("same", "buy", quantity, price, START)
    assert accounting.position() == (Decimal(quantity), -FEE)


@settings(derandomize=True, database=None, max_examples=24)
@given(quantity=st.integers(1, 1_000), close_price=st.integers(1, 10_000), profit=st.integers(1, 1_000))
def test_covering_short_realizes_entry_minus_exit_less_both_fees(quantity: int, close_price: int, profit: int) -> None:
    accounting = Accounting()
    accounting.record("open", "sell", quantity, close_price + profit, START)
    accounting.record("close", "buy", quantity, close_price, START + timedelta(seconds=1))
    assert accounting.position() == (Decimal(0), Decimal(quantity * profit) - 2 * FEE)


@settings(derandomize=True, database=None, max_examples=24)
@given(quantity=st.integers(1, 1_000), price=st.integers(1, 10_000), days=st.integers(1, 7))
def test_daily_loss_rolls_over_without_a_new_fill(quantity: int, price: int, days: int) -> None:
    accounting = Accounting()
    accounting.record("one", "buy", quantity, price, START)
    assert accounting.daily_pnl(START) == -FEE
    assert accounting.daily_pnl(START + timedelta(days=days)) == Decimal(0)
