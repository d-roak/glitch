"""
tests/integration/harness.py — Integration test pipeline harness.

Wires together a deterministic, network-free simulation of:
  MockDataSource → SignalEngine → PaperBroker → (LimitChecker + PnLTracker)

All components are designed for pytest integration tests; no live network
calls are made anywhere in this module.
"""

from __future__ import annotations

import logging
from dataclasses import dataclass, field
from datetime import datetime, timezone
from decimal import Decimal
from typing import Iterator

from pnl_tracker import Fill, PnLTracker

log = logging.getLogger(__name__)


# ---------------------------------------------------------------------------
# Data types
# ---------------------------------------------------------------------------


@dataclass
class Quote:
    symbol: str
    bid: Decimal
    ask: Decimal
    timestamp: datetime = field(default_factory=lambda: datetime.now(timezone.utc))


@dataclass
class OrderRequest:
    symbol: str
    side: str       # "buy" | "sell"
    price: Decimal
    quantity: Decimal


@dataclass
class OrderResult:
    order_id: str
    symbol: str
    side: str
    price: Decimal
    quantity: Decimal
    status: str                    # "filled" | "blocked"
    rejection_reason: str | None = None


@dataclass
class Signal:
    symbol: str
    side: str       # "buy" | "sell"
    price: Decimal
    quantity: Decimal


# ---------------------------------------------------------------------------
# Risk limits + checker (mirrors risk/src/limits.rs)
# ---------------------------------------------------------------------------


@dataclass
class RiskLimits:
    max_position_usd: Decimal = Decimal("50")
    max_open_positions: int = 5
    max_daily_loss_usd: Decimal = Decimal("150")


class RiskViolation(Exception):
    """Raised when a pre-trade risk check fails."""


class LimitChecker:
    """
    Pre-trade risk gate — Python mirror of risk/src/limits.rs LimitChecker.

    Checks in order:
      1. Daily loss limit  — blocks all trading once breached
      2. Position size limit — projected notional vs. max_position_usd
      3. Open position count — only checked when opening a new symbol
    """

    def __init__(self, limits: RiskLimits | None = None) -> None:
        self.limits = limits or RiskLimits()

    def check(self, order: OrderRequest, tracker: PnLTracker) -> None:
        """
        Validate *order* against hard limits using *tracker* state.
        Raises RiskViolation (and logs a WARNING) on any breach.
        """
        # 1. Daily loss limit.
        daily_loss = -tracker.daily_pnl
        if daily_loss >= self.limits.max_daily_loss_usd:
            msg = (
                f"daily loss limit exceeded: realized loss ${daily_loss:.2f}"
                f" >= limit ${self.limits.max_daily_loss_usd:.2f}"
            )
            log.warning("RISK BLOCK: %s", msg)
            raise RiskViolation(msg)

        # 2. Position size limit.
        pos = tracker.positions.get(order.symbol)
        current_qty = pos.net_qty if pos else Decimal("0")
        if order.side == "buy":
            projected_qty = current_qty + order.quantity
        else:
            projected_qty = current_qty - order.quantity
        projected_value = abs(projected_qty) * order.price

        if projected_value > self.limits.max_position_usd:
            msg = (
                f"position size limit exceeded: projected notional"
                f" ${projected_value:.2f} > max ${self.limits.max_position_usd:.2f}"
                f" for {order.symbol}"
            )
            log.warning("RISK BLOCK: %s", msg)
            raise RiskViolation(msg)

        # 3. Open position count — only fires when opening a new symbol.
        is_new_symbol = current_qty == Decimal("0")
        if is_new_symbol:
            open_count = sum(
                1 for p in tracker.positions.values() if p.net_qty != Decimal("0")
            )
            if open_count >= self.limits.max_open_positions:
                msg = (
                    f"open position limit exceeded:"
                    f" {open_count} >= {self.limits.max_open_positions}"
                )
                log.warning("RISK BLOCK: %s", msg)
                raise RiskViolation(msg)


# ---------------------------------------------------------------------------
# Mock data source
# ---------------------------------------------------------------------------


class MockDataSource:
    """
    Emits a fixed sequence of Quote events.
    No network calls — quotes are provided at construction time.
    """

    def __init__(self, quotes: list[Quote]) -> None:
        self._quotes = quotes

    def stream(self) -> Iterator[Quote]:
        yield from self._quotes


# ---------------------------------------------------------------------------
# Signal engine
# ---------------------------------------------------------------------------


class SignalEngine:
    """
    Threshold-based signal generator for integration testing.

    Rules (per symbol):
      - BUY  when ask_price < buy_threshold
      - SELL when bid_price > sell_threshold
      - No signal when prices are within the band
    """

    def __init__(
        self,
        symbol: str,
        buy_threshold: Decimal,
        sell_threshold: Decimal,
        order_quantity: Decimal,
    ) -> None:
        self.symbol = symbol
        self.buy_threshold = buy_threshold
        self.sell_threshold = sell_threshold
        self.order_quantity = order_quantity

    def evaluate(self, quote: Quote) -> Signal | None:
        if quote.symbol != self.symbol:
            return None
        if quote.ask < self.buy_threshold:
            return Signal(
                symbol=quote.symbol,
                side="buy",
                price=quote.ask,
                quantity=self.order_quantity,
            )
        if quote.bid > self.sell_threshold:
            return Signal(
                symbol=quote.symbol,
                side="sell",
                price=quote.bid,
                quantity=self.order_quantity,
            )
        return None


# ---------------------------------------------------------------------------
# Paper broker
# ---------------------------------------------------------------------------


class PaperBroker:
    """
    Simulates order execution without live network calls.

    For each submitted order:
      - Runs pre-trade risk checks via LimitChecker.
      - On pass: records a fill in PnLTracker; returns status="filled".
      - On risk block: returns status="blocked" with rejection_reason set.
    """

    def __init__(self, tracker: PnLTracker, checker: LimitChecker) -> None:
        self.tracker = tracker
        self.checker = checker
        self._counter = 0
        self.orders: list[OrderResult] = []

    def submit(self, order: OrderRequest) -> OrderResult:
        self._counter += 1
        order_id = f"paper-{self._counter:04d}"

        try:
            self.checker.check(order, self.tracker)
        except RiskViolation as exc:
            result = OrderResult(
                order_id=order_id,
                symbol=order.symbol,
                side=order.side,
                price=order.price,
                quantity=order.quantity,
                status="blocked",
                rejection_reason=str(exc),
            )
            self.orders.append(result)
            return result

        fill = Fill(
            id=f"fill-{self._counter:04d}",
            order_id=order_id,
            symbol=order.symbol,
            side=order.side,
            quantity=order.quantity,
            price=order.price,
            fee=Decimal("0"),
            timestamp=datetime.now(timezone.utc),
        )
        self.tracker.record_fill(fill)

        result = OrderResult(
            order_id=order_id,
            symbol=order.symbol,
            side=order.side,
            price=order.price,
            quantity=order.quantity,
            status="filled",
        )
        self.orders.append(result)
        return result


# ---------------------------------------------------------------------------
# Pipeline runner
# ---------------------------------------------------------------------------


class Pipeline:
    """
    End-to-end pipeline: data source → signal engine → paper broker.
    Collects signals and order results for assertion in tests.
    """

    def __init__(
        self, source: MockDataSource, engine: SignalEngine, broker: PaperBroker
    ) -> None:
        self.source = source
        self.engine = engine
        self.broker = broker
        self.signals: list[Signal] = []

    def run(self) -> None:
        for quote in self.source.stream():
            signal = self.engine.evaluate(quote)
            if signal is None:
                continue
            self.signals.append(signal)
            self.broker.submit(
                OrderRequest(
                    symbol=signal.symbol,
                    side=signal.side,
                    price=signal.price,
                    quantity=signal.quantity,
                )
            )
