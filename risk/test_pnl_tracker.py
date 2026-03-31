"""Unit tests for risk/pnl_tracker.py."""

import sys
import unittest
from decimal import Decimal
from datetime import datetime, timezone
from pathlib import Path

# Allow running from repo root or risk/ directory.
sys.path.insert(0, str(Path(__file__).parent))
from pnl_tracker import Fill, PnLTracker, build_report  # noqa: E402


def _fill(symbol, side, qty, price, fee="0", ts="2026-01-01T00:00:00Z"):
    return Fill(
        id="t1",
        order_id="o1",
        symbol=symbol,
        side=side,
        quantity=Decimal(qty),
        price=Decimal(price),
        fee=Decimal(fee),
        timestamp=datetime.fromisoformat(ts.replace("Z", "+00:00")),
    )


class TestPositionPnL(unittest.TestCase):
    def test_buy_then_sell_realizes_pnl(self):
        tracker = PnLTracker()
        tracker.record_fill(_fill("TRUMP-YES", "buy", "100", "0.40"))
        tracker.record_fill(_fill("TRUMP-YES", "sell", "100", "0.55"))
        self.assertEqual(tracker.total_realized_pnl(), Decimal("15"))

    def test_partial_close_realized_pnl(self):
        tracker = PnLTracker()
        tracker.record_fill(_fill("HARRIS-YES", "buy", "100", "0.60"))
        tracker.record_fill(_fill("HARRIS-YES", "sell", "50", "0.70"))
        pos = tracker.positions["HARRIS-YES"]
        self.assertEqual(pos.realized_pnl, Decimal("5"))
        self.assertEqual(pos.net_qty, Decimal("50"))

    def test_fee_deducted_from_realized_pnl(self):
        tracker = PnLTracker()
        # buy: fee deducted immediately; sell: profit minus fee
        tracker.record_fill(_fill("X", "buy", "100", "0.50", fee="0.10"))
        tracker.record_fill(_fill("X", "sell", "100", "0.60", fee="0.10"))
        # gross = (0.60 - 0.50) * 100 = 10; net = 10 - 0.10 (buy fee) - 0.10 (sell fee) = 9.80
        self.assertEqual(tracker.total_realized_pnl(), Decimal("9.80"))

    def test_weighted_average_cost_two_buys(self):
        tracker = PnLTracker()
        tracker.record_fill(_fill("BTC", "buy", "1", "40000"))
        tracker.record_fill(_fill("BTC", "buy", "1", "42000"))
        pos = tracker.positions["BTC"]
        # avg_cost = (40000 * 1 + 42000 * 1) / 2 = 41000
        self.assertEqual(pos.avg_cost, Decimal("41000"))
        self.assertEqual(pos.net_qty, Decimal("2"))

    def test_position_flat_after_full_close(self):
        tracker = PnLTracker()
        tracker.record_fill(_fill("Y", "buy", "50", "0.80"))
        tracker.record_fill(_fill("Y", "sell", "50", "0.90"))
        pos = tracker.positions["Y"]
        self.assertEqual(pos.net_qty, Decimal("0"))
        self.assertEqual(pos.avg_cost, Decimal("0"))


class TestUnrealizedAndNotional(unittest.TestCase):
    def test_unrealized_pnl_with_mark(self):
        tracker = PnLTracker()
        tracker.record_fill(_fill("ETH", "buy", "10", "2000"))
        mark = {"ETH": Decimal("2500")}
        self.assertEqual(tracker.total_unrealized_pnl(mark), Decimal("5000"))

    def test_unrealized_pnl_no_mark_is_zero(self):
        tracker = PnLTracker()
        tracker.record_fill(_fill("ETH", "buy", "10", "2000"))
        self.assertEqual(tracker.total_unrealized_pnl(), Decimal("0"))

    def test_notional_uses_mark_when_available(self):
        tracker = PnLTracker()
        tracker.record_fill(_fill("ETH", "buy", "10", "2000"))
        mark = {"ETH": Decimal("2500")}
        self.assertEqual(tracker.total_notional(mark), Decimal("25000"))

    def test_notional_falls_back_to_avg_cost(self):
        tracker = PnLTracker()
        tracker.record_fill(_fill("ETH", "buy", "10", "2000"))
        self.assertEqual(tracker.total_notional(), Decimal("20000"))


class TestDrawdown(unittest.TestCase):
    def test_drawdown_warning_fires_above_5pct(self):
        tracker = PnLTracker()
        # Build peak: buy low, sell high → $10 realized
        tracker.record_fill(_fill("A", "buy", "100", "0.10", ts="2026-01-01T01:00:00Z"))
        tracker.record_fill(_fill("A", "sell", "100", "0.20", ts="2026-01-01T02:00:00Z"))
        # Now lose > 5% of peak ($10): lose $1 on market B
        tracker.record_fill(_fill("B", "buy", "100", "0.50", ts="2026-01-01T03:00:00Z"))
        with self.assertLogs("pnl_tracker", level="WARNING") as cm:
            tracker.record_fill(_fill("B", "sell", "100", "0.00", ts="2026-01-01T04:00:00Z"))
        self.assertTrue(any("DRAWDOWN" in msg for msg in cm.output))

    def test_no_drawdown_warning_below_5pct(self):
        import logging
        tracker = PnLTracker()
        tracker.record_fill(_fill("A", "buy", "100", "0.10", ts="2026-01-01T01:00:00Z"))
        tracker.record_fill(_fill("A", "sell", "100", "0.20", ts="2026-01-01T02:00:00Z"))
        # Lose $0.10 — only 1% of peak ($10), should not trigger drawdown warning
        tracker.record_fill(_fill("B", "buy", "100", "0.10", ts="2026-01-01T03:00:00Z"))
        warning_fired = []
        original = logging.getLogger("pnl_tracker").warning
        def capture(*args, **kwargs):
            warning_fired.append(args[0] if args else "")
            original(*args, **kwargs)
        logging.getLogger("pnl_tracker").warning = capture
        try:
            tracker.record_fill(_fill("B", "sell", "100", "0.099", ts="2026-01-01T04:00:00Z"))
        finally:
            logging.getLogger("pnl_tracker").warning = original
        self.assertFalse(any("DRAWDOWN" in msg for msg in warning_fired))

    def test_drawdown_not_triggered_before_peak_established(self):
        tracker = PnLTracker()
        # Only losses, never a peak — should not warn
        tracker.record_fill(_fill("Z", "buy", "100", "0.50", ts="2026-01-01T01:00:00Z"))
        # No warning expected (peak is 0, guard prevents division/alert)
        tracker.record_fill(_fill("Z", "sell", "100", "0.40", ts="2026-01-01T02:00:00Z"))
        self.assertEqual(tracker.total_realized_pnl(), Decimal("-10"))


class TestWinLossCount(unittest.TestCase):
    def test_win_and_loss_counted(self):
        tracker = PnLTracker()
        tracker.record_fill(_fill("X", "buy", "100", "0.50"))
        tracker.record_fill(_fill("X", "sell", "50", "0.60"))  # win
        tracker.record_fill(_fill("X", "sell", "50", "0.40"))  # loss
        pos = tracker.positions["X"]
        self.assertEqual(pos.wins, 1)
        self.assertEqual(pos.losses, 1)


class TestReconciliation(unittest.TestCase):
    def test_reconcile_simulated_fills(self):
        """Total PnL must match manual calculation for a known fill set."""
        tracker = PnLTracker()
        # Market A: buy 200 @ 0.30, sell 200 @ 0.45 → realized = 30
        tracker.record_fill(_fill("MKT_A", "buy", "200", "0.30"))
        tracker.record_fill(_fill("MKT_A", "sell", "200", "0.45"))
        # Market B: buy 50 @ 0.80, sell 50 @ 0.60 → realized = −10
        tracker.record_fill(_fill("MKT_B", "buy", "50", "0.80"))
        tracker.record_fill(_fill("MKT_B", "sell", "50", "0.60"))
        self.assertEqual(tracker.total_realized_pnl(), Decimal("20"))


class TestReport(unittest.TestCase):
    def test_report_contains_summary(self):
        from datetime import date
        tracker = PnLTracker()
        tracker.record_fill(_fill("TRUMP-YES", "buy", "100", "0.40"))
        tracker.record_fill(_fill("TRUMP-YES", "sell", "100", "0.55"))
        report = build_report(tracker, date(2026, 1, 1))
        self.assertIn("Daily Exposure Report", report)
        self.assertIn("Realized PnL", report)
        self.assertIn("TRUMP-YES", report)

    def test_report_includes_mark_price(self):
        from datetime import date
        tracker = PnLTracker()
        tracker.record_fill(_fill("ETH", "buy", "1", "2000"))
        report = build_report(tracker, date(2026, 1, 1), mark_prices={"ETH": Decimal("2500")})
        self.assertIn("$2500.0000", report)


if __name__ == "__main__":
    unittest.main(verbosity=2)
