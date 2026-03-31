"""
tests/integration/test_pipeline.py — End-to-end strategy pipeline integration tests.

Three scenarios required by GLI-26:
  A. Normal signal: order placed and risk check passes
  B. Risk limit breached: order blocked, alert logged
  C. No signal: no order generated, system idles correctly

No live network calls — all market data and fills are deterministic.
"""

from __future__ import annotations

import logging
from datetime import datetime, timezone
from decimal import Decimal

import pytest

from harness import (
    LimitChecker,
    MockDataSource,
    PaperBroker,
    Pipeline,
    Quote,
    RiskLimits,
    SignalEngine,
)
from pnl_tracker import Fill, PnLTracker

TRUMP = "TRUMP-YES"
_TS = datetime(2026, 1, 15, 12, 0, 0, tzinfo=timezone.utc)

# Default signal thresholds used across tests unless overridden.
_BUY_THRESHOLD = Decimal("0.40")
_SELL_THRESHOLD = Decimal("0.60")
_ORDER_QTY = Decimal("50")


# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------


def _make_pipeline(
    quotes: list[Quote],
    *,
    tracker: PnLTracker | None = None,
    limits: RiskLimits | None = None,
    buy_threshold: Decimal = _BUY_THRESHOLD,
    sell_threshold: Decimal = _SELL_THRESHOLD,
    order_qty: Decimal = _ORDER_QTY,
    symbol: str = TRUMP,
) -> tuple[Pipeline, PaperBroker, PnLTracker]:
    tracker = tracker or PnLTracker()
    checker = LimitChecker(limits)
    broker = PaperBroker(tracker, checker)
    source = MockDataSource(quotes)
    engine = SignalEngine(
        symbol=symbol,
        buy_threshold=buy_threshold,
        sell_threshold=sell_threshold,
        order_quantity=order_qty,
    )
    pipeline = Pipeline(source, engine, broker)
    return pipeline, broker, tracker


def _fill(symbol: str, side: str, qty: str, price: str) -> Fill:
    return Fill(
        id="pre",
        order_id="pre-order",
        symbol=symbol,
        side=side,
        quantity=Decimal(qty),
        price=Decimal(price),
        fee=Decimal("0"),
        timestamp=_TS,
    )


# ---------------------------------------------------------------------------
# Scenario A — Normal signal: order placed, risk check passes
# ---------------------------------------------------------------------------


class TestNormalSignal:
    """
    Verify the happy path: a valid market signal flows through the full
    pipeline, passes all risk checks, and results in a recorded fill.
    """

    def test_buy_signal_fills_and_opens_position(self) -> None:
        """ask < buy_threshold → BUY signal → fill recorded → position opens."""
        quotes = [Quote(symbol=TRUMP, bid=Decimal("0.35"), ask=Decimal("0.37"), timestamp=_TS)]
        # 50 shares @ 0.37 = $18.50 notional — well below the $50 position limit.
        pipeline, broker, tracker = _make_pipeline(quotes)

        pipeline.run()

        assert len(pipeline.signals) == 1, "expected exactly one BUY signal"
        assert pipeline.signals[0].side == "buy"

        assert len(broker.orders) == 1
        order = broker.orders[0]
        assert order.status == "filled"
        assert order.symbol == TRUMP
        assert order.side == "buy"
        assert order.rejection_reason is None

        pos = tracker.positions.get(TRUMP)
        assert pos is not None, "position should be open after fill"
        assert pos.net_qty == Decimal("50")

    def test_sell_signal_fills_and_closes_position(self) -> None:
        """bid > sell_threshold → SELL signal → fill recorded → position closes."""
        # Pre-open a long before the sell signal arrives.
        tracker = PnLTracker()
        tracker.record_fill(_fill(TRUMP, "buy", "50", "0.40"))

        quotes = [Quote(symbol=TRUMP, bid=Decimal("0.65"), ask=Decimal("0.67"), timestamp=_TS)]
        pipeline, broker, _ = _make_pipeline(quotes, tracker=tracker)

        pipeline.run()

        assert len(pipeline.signals) == 1
        assert pipeline.signals[0].side == "sell"

        order = broker.orders[0]
        assert order.status == "filled"

        pos = tracker.positions[TRUMP]
        assert pos.net_qty == Decimal("0"), "position should be flat after full close"
        # Realized PnL: (0.65 − 0.40) × 50 = $12.50
        assert pos.realized_pnl == Decimal("12.5")

    def test_risk_check_passes_for_small_order(self) -> None:
        """A single small order must never be blocked by default limits."""
        quotes = [Quote(symbol=TRUMP, bid=Decimal("0.30"), ask=Decimal("0.32"), timestamp=_TS)]
        # 10 shares @ 0.32 = $3.20 notional — far below any default limit.
        pipeline, broker, _ = _make_pipeline(quotes, order_qty=Decimal("10"))

        pipeline.run()

        assert broker.orders[0].status == "filled"

    def test_multiple_signals_all_filled(self) -> None:
        """All valid signals in a multi-quote feed should produce filled orders."""
        quotes = [
            Quote(symbol=TRUMP, bid=Decimal("0.35"), ask=Decimal("0.37"), timestamp=_TS),
            Quote(symbol=TRUMP, bid=Decimal("0.36"), ask=Decimal("0.38"), timestamp=_TS),
        ]
        # Use quantity=10 so two fills stay within the $50 position limit.
        pipeline, broker, tracker = _make_pipeline(quotes, order_qty=Decimal("10"))

        pipeline.run()

        assert len(pipeline.signals) == 2
        assert all(o.status == "filled" for o in broker.orders)
        assert tracker.positions[TRUMP].net_qty == Decimal("20")


# ---------------------------------------------------------------------------
# Scenario B — Risk limit breached: order blocked, alert logged
# ---------------------------------------------------------------------------


class TestRiskLimitBreached:
    """
    Verify that the risk gate fires correctly and the system logs a warning
    instead of silently passing a dangerous order.
    """

    def test_daily_loss_limit_blocks_order_and_logs_warning(self, caplog: pytest.LogCaptureFixture) -> None:
        """
        After a $10 realized loss, a new order must be blocked when the daily
        loss cap is set to $5.  A WARNING-level risk alert must be emitted.
        """
        limits = RiskLimits(
            max_position_usd=Decimal("100"),
            max_open_positions=5,
            max_daily_loss_usd=Decimal("5"),
        )
        tracker = PnLTracker()
        # Incur $10 daily loss: buy 100 @ 0.50, sell 100 @ 0.40.
        tracker.record_fill(_fill(TRUMP, "buy", "100", "0.50"))
        tracker.record_fill(_fill(TRUMP, "sell", "100", "0.40"))

        quotes = [Quote(symbol=TRUMP, bid=Decimal("0.35"), ask=Decimal("0.37"), timestamp=_TS)]
        pipeline, broker, _ = _make_pipeline(quotes, tracker=tracker, limits=limits)

        with caplog.at_level(logging.WARNING):
            pipeline.run()

        assert len(broker.orders) == 1
        order = broker.orders[0]
        assert order.status == "blocked", "order must be blocked when daily loss limit exceeded"
        assert order.rejection_reason is not None
        assert "daily loss" in order.rejection_reason.lower()

        risk_warnings = [r for r in caplog.records if r.levelno >= logging.WARNING and "RISK BLOCK" in r.message]
        assert risk_warnings, "expected at least one RISK BLOCK warning in logs"

    def test_position_size_limit_blocks_oversized_order_and_logs_warning(
        self, caplog: pytest.LogCaptureFixture
    ) -> None:
        """
        An order whose projected notional exceeds max_position_usd must be
        blocked and a warning logged.
        """
        limits = RiskLimits(
            max_position_usd=Decimal("10"),
            max_open_positions=5,
            max_daily_loss_usd=Decimal("150"),
        )
        # buy 100 @ 0.37 = $37 notional > $10 limit → blocked
        quotes = [Quote(symbol=TRUMP, bid=Decimal("0.35"), ask=Decimal("0.37"), timestamp=_TS)]
        pipeline, broker, _ = _make_pipeline(quotes, limits=limits, order_qty=Decimal("100"))

        with caplog.at_level(logging.WARNING):
            pipeline.run()

        order = broker.orders[0]
        assert order.status == "blocked"
        assert "position size" in order.rejection_reason.lower()

        risk_warnings = [r for r in caplog.records if "RISK BLOCK" in r.message]
        assert risk_warnings

    def test_open_position_limit_blocks_new_symbol(self, caplog: pytest.LogCaptureFixture) -> None:
        """
        When max_open_positions unique symbols are already open, an order on a
        sixth symbol must be blocked.
        """
        limits = RiskLimits(
            max_position_usd=Decimal("100"),
            max_open_positions=2,   # tight cap for test
            max_daily_loss_usd=Decimal("150"),
        )
        tracker = PnLTracker()
        # Pre-open 2 positions on different symbols.
        for sym in ["MKT-A", "MKT-B"]:
            tracker.record_fill(_fill(sym, "buy", "10", "0.50"))

        # Now attempt a third — must be blocked.
        quotes = [Quote(symbol="MKT-C", bid=Decimal("0.35"), ask=Decimal("0.37"), timestamp=_TS)]
        checker = LimitChecker(limits)
        broker = PaperBroker(tracker, checker)
        source = MockDataSource(quotes)
        engine = SignalEngine(
            symbol="MKT-C",
            buy_threshold=Decimal("0.40"),
            sell_threshold=Decimal("0.60"),
            order_quantity=Decimal("10"),
        )
        pipeline = Pipeline(source, engine, broker)

        with caplog.at_level(logging.WARNING):
            pipeline.run()

        order = broker.orders[0]
        assert order.status == "blocked"
        assert "open position" in order.rejection_reason.lower()

    def test_blocked_order_does_not_record_fill(self) -> None:
        """A blocked order must never update the PnLTracker."""
        limits = RiskLimits(max_daily_loss_usd=Decimal("5"))
        tracker = PnLTracker()
        tracker.record_fill(_fill(TRUMP, "buy", "100", "0.50"))
        tracker.record_fill(_fill(TRUMP, "sell", "100", "0.40"))

        realized_before = tracker.total_realized_pnl()

        quotes = [Quote(symbol=TRUMP, bid=Decimal("0.35"), ask=Decimal("0.37"), timestamp=_TS)]
        pipeline, _, _ = _make_pipeline(quotes, tracker=tracker, limits=limits)
        pipeline.run()

        assert tracker.total_realized_pnl() == realized_before, (
            "blocked order must not mutate tracker state"
        )


# ---------------------------------------------------------------------------
# Scenario C — No signal: no order generated, system idles correctly
# ---------------------------------------------------------------------------


class TestNoSignal:
    """
    Verify that the pipeline stays silent and does not submit any orders
    when the signal engine finds no actionable quotes.
    """

    def test_price_in_band_generates_no_signal(self) -> None:
        """
        bid=0.45, ask=0.55 — ask > buy_threshold(0.40), bid < sell_threshold(0.60)
        → no signal, no order, tracker unchanged.
        """
        quotes = [Quote(symbol=TRUMP, bid=Decimal("0.45"), ask=Decimal("0.55"), timestamp=_TS)]
        pipeline, broker, tracker = _make_pipeline(quotes)

        pipeline.run()

        assert len(pipeline.signals) == 0, "no signal expected when prices are within the band"
        assert len(broker.orders) == 0
        assert tracker.total_notional() == Decimal("0")

    def test_wrong_symbol_is_ignored(self) -> None:
        """Quotes for a symbol the engine is not configured on must be silently dropped."""
        quotes = [
            Quote(symbol="HARRIS-YES", bid=Decimal("0.35"), ask=Decimal("0.37"), timestamp=_TS)
        ]
        pipeline, broker, _ = _make_pipeline(quotes, symbol=TRUMP)

        pipeline.run()

        assert len(pipeline.signals) == 0
        assert len(broker.orders) == 0

    def test_empty_feed_leaves_system_idle(self) -> None:
        """An empty market feed must produce no signals and no orders."""
        pipeline, broker, tracker = _make_pipeline([])

        pipeline.run()

        assert len(pipeline.signals) == 0
        assert len(broker.orders) == 0
        assert tracker.positions == {}

    def test_mixed_feed_only_signals_on_crossing_quotes(self) -> None:
        """
        A feed with both in-band and out-of-band quotes must only produce
        signals for the quotes that cross a threshold.
        """
        quotes = [
            # in-band — no signal
            Quote(symbol=TRUMP, bid=Decimal("0.45"), ask=Decimal("0.55"), timestamp=_TS),
            # below buy threshold — BUY signal
            Quote(symbol=TRUMP, bid=Decimal("0.35"), ask=Decimal("0.37"), timestamp=_TS),
            # in-band again — no signal
            Quote(symbol=TRUMP, bid=Decimal("0.48"), ask=Decimal("0.52"), timestamp=_TS),
        ]
        pipeline, broker, tracker = _make_pipeline(quotes)

        pipeline.run()

        assert len(pipeline.signals) == 1
        assert pipeline.signals[0].side == "buy"
        assert len(broker.orders) == 1
        assert broker.orders[0].status == "filled"
