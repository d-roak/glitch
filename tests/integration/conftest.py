"""
tests/integration/conftest.py — Shared pytest fixtures for integration tests.
"""

from __future__ import annotations

import json
from datetime import datetime, timezone
from decimal import Decimal
from pathlib import Path

import pytest

from harness import LimitChecker, MockDataSource, PaperBroker, Quote, RiskLimits
from pnl_tracker import Fill, PnLTracker

FIXTURES_DIR = Path(__file__).parents[1] / "fixtures"
TRUMP = "TRUMP-YES"
_TS = datetime(2026, 1, 15, 12, 0, 0, tzinfo=timezone.utc)


# ---------------------------------------------------------------------------
# Helper
# ---------------------------------------------------------------------------


def make_fill(
    symbol: str,
    side: str,
    qty: str,
    price: str,
    fee: str = "0",
    ts: datetime = _TS,
) -> Fill:
    return Fill(
        id="pre",
        order_id="pre-order",
        symbol=symbol,
        side=side,
        quantity=Decimal(qty),
        price=Decimal(price),
        fee=Decimal(fee),
        timestamp=ts,
    )


# ---------------------------------------------------------------------------
# Shared fixtures
# ---------------------------------------------------------------------------


@pytest.fixture
def default_tracker() -> PnLTracker:
    return PnLTracker()


@pytest.fixture
def default_checker() -> LimitChecker:
    return LimitChecker()


@pytest.fixture
def default_broker(default_tracker: PnLTracker, default_checker: LimitChecker) -> PaperBroker:
    return PaperBroker(default_tracker, default_checker)


@pytest.fixture
def fixture_quotes() -> list[Quote]:
    """Load the canonical quote fixtures from tests/fixtures/quotes.json."""
    raw = json.loads((FIXTURES_DIR / "quotes.json").read_text())
    return [
        Quote(
            symbol=q["symbol"],
            bid=Decimal(q["bid"]),
            ask=Decimal(q["ask"]),
            timestamp=datetime.fromisoformat(q["timestamp"].replace("Z", "+00:00")),
        )
        for q in raw
    ]


@pytest.fixture
def tracker_with_loss() -> PnLTracker:
    """
    PnLTracker pre-loaded with a $10 realized loss on TRUMP-YES.
    Used to set up daily loss limit breach scenarios.
    (Bought 100 @ 0.50, sold 100 @ 0.40 → loss = $10)
    """
    tracker = PnLTracker()
    tracker.record_fill(make_fill(TRUMP, "buy", "100", "0.50"))
    tracker.record_fill(make_fill(TRUMP, "sell", "100", "0.40"))
    return tracker


@pytest.fixture
def tight_limits() -> RiskLimits:
    """Risk limits with a $5 daily-loss cap for breach scenario tests."""
    return RiskLimits(
        max_position_usd=Decimal("100"),
        max_open_positions=5,
        max_daily_loss_usd=Decimal("5"),
    )
