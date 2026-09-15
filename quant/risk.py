"""Decimal risk checks and deterministic fill accounting for native perpetuals."""

from __future__ import annotations

import re
from collections.abc import Mapping
from dataclasses import dataclass
from datetime import UTC, date, datetime
from decimal import Decimal
from types import MappingProxyType
from typing import Literal

Side = Literal["buy", "sell"]
ZERO = Decimal(0)


class RiskError(ValueError):
    """An order or account state cannot be accepted safely."""


@dataclass(frozen=True)
class Order:
    client_id: str
    coin: str
    side: Side
    quantity: Decimal
    limit_price: Decimal
    reduce_only: bool = False


@dataclass(frozen=True)
class Instrument:
    coin: str
    sz_decimals: int


@dataclass(frozen=True)
class Quote:
    coin: str
    bid: Decimal
    ask: Decimal
    observed_at: datetime


@dataclass(frozen=True)
class Account:
    equity: Decimal
    positions: Mapping[str, Decimal]
    open_orders: tuple[Order, ...]
    marks: Mapping[str, Decimal]
    daily_pnl: Decimal
    observed_at: datetime
    halted: bool = False

    def __post_init__(self) -> None:
        object.__setattr__(self, "positions", MappingProxyType(dict(self.positions)))
        object.__setattr__(self, "marks", MappingProxyType(dict(self.marks)))
        object.__setattr__(self, "open_orders", tuple(self.open_orders))


@dataclass(frozen=True)
class RiskLimits:
    symbols: frozenset[str]
    max_order_usd: Decimal
    max_position_usd: Decimal
    max_gross_usd: Decimal
    max_daily_loss_usd: Decimal
    max_quote_age_seconds: int
    max_account_age_seconds: int
    max_price_deviation: Decimal


def _decimal(value: Decimal, name: str, *, positive: bool = False) -> None:
    if not isinstance(value, Decimal) or not value.is_finite():
        raise RiskError(f"{name} must be a finite Decimal")
    # Bound input precision before arithmetic; exchange values fit this envelope.
    if len(value.as_tuple().digits) > 24 or abs(value.adjusted()) > 24:
        raise RiskError(f"{name} exceeds supported decimal precision")
    if positive and value <= ZERO:
        raise RiskError(f"{name} must be positive")


def _coin(value: str) -> None:
    if not isinstance(value, str) or re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]{0,31}", value) is None:
        raise RiskError("coin must be a native perpetual symbol (no spot or builder-deployed markets)")


def _aware(value: datetime, name: str) -> None:
    if not isinstance(value, datetime) or value.tzinfo is None or value.utcoffset() is None:
        raise RiskError(f"{name} requires a timezone-aware timestamp")


def _fresh(timestamp: datetime, now: datetime, maximum: int, name: str) -> None:
    _aware(timestamp, name)
    age = (now - timestamp).total_seconds()
    if age < 0 or age > maximum:
        raise RiskError(f"{name} timestamp must be current and no older than {maximum} seconds")


def _order_valid(order: Order) -> None:
    if not isinstance(order.client_id, str) or re.fullmatch(r"0x[0-9a-fA-F]{32}", order.client_id) is None:
        raise RiskError("client_id must be 0x followed by 32 hexadecimal digits")
    _coin(order.coin)
    if order.side not in ("buy", "sell"):
        raise RiskError("side must be buy or sell")
    if type(order.reduce_only) is not bool:
        raise RiskError("reduce_only must be a boolean")
    _decimal(order.quantity, "quantity", positive=True)
    _decimal(order.limit_price, "limit_price", positive=True)


def _precision(order: Order, instrument: Instrument) -> None:
    _coin(instrument.coin)
    if type(instrument.sz_decimals) is not int or not 0 <= instrument.sz_decimals <= 6:
        raise RiskError("instrument sz_decimals must be an integer between 0 and 6")
    if order.coin != instrument.coin:
        raise RiskError("order and instrument coin must match")
    quantity = order.quantity.normalize()
    price = order.limit_price.normalize()
    quantity_exponent = quantity.as_tuple().exponent
    price_exponent = price.as_tuple().exponent
    if not isinstance(quantity_exponent, int) or not isinstance(price_exponent, int):
        raise RiskError("quantity and price must use finite decimal exponents")
    if quantity_exponent < -instrument.sz_decimals:
        raise RiskError("quantity precision exceeds instrument sz_decimals")
    if price_exponent < -(6 - instrument.sz_decimals):
        raise RiskError("price precision exceeds perpetual decimal places")
    if price != price.to_integral_value() and len(price.as_tuple().digits) > 5:
        raise RiskError("price precision exceeds 5 significant figures")


def _limits_valid(limits: RiskLimits) -> None:
    if not isinstance(limits.symbols, frozenset) or not limits.symbols:
        raise RiskError("symbols must be a nonempty frozenset allowlist")
    for symbol in limits.symbols:
        _coin(symbol)
    for name in ("max_order_usd", "max_position_usd", "max_gross_usd", "max_daily_loss_usd", "max_price_deviation"):
        _decimal(getattr(limits, name), name, positive=True)
    if limits.max_price_deviation >= 1:
        raise RiskError("max_price_deviation must be less than 1")
    for name in ("max_quote_age_seconds", "max_account_age_seconds"):
        value = getattr(limits, name)
        if type(value) is not int or value <= 0:
            raise RiskError(f"{name} must be a positive integer")


def _account_valid(account: Account) -> None:
    _decimal(account.equity, "equity", positive=True)
    _decimal(account.daily_pnl, "daily_pnl")
    if type(account.halted) is not bool:
        raise RiskError("account halted must be a boolean")
    for coin, quantity in account.positions.items():
        _coin(coin)
        _decimal(quantity, f"position {coin}")
        if quantity and coin not in account.marks:
            raise RiskError(f"missing mark for position {coin}")
    for coin, mark in account.marks.items():
        _coin(coin)
        _decimal(mark, f"mark {coin}", positive=True)
    seen: set[str] = set()
    for pending in account.open_orders:
        _order_valid(pending)
        identifier = pending.client_id.lower()
        if identifier in seen:
            raise RiskError("duplicate open-order client_id")
        seen.add(identifier)


def check_order(
    order: Order,
    instrument: Instrument,
    quote: Quote,
    account: Account,
    limits: RiskLimits,
    *,
    now: datetime,
) -> None:
    """Reject unsafe orders; callers must serialize checks and submission/reconciliation."""
    _aware(now, "now")
    _limits_valid(limits)
    _order_valid(order)
    if order.coin not in limits.symbols:
        raise RiskError(f"coin must be allowed: {', '.join(sorted(limits.symbols))}")
    _precision(order, instrument)
    _fresh(quote.observed_at, now, limits.max_quote_age_seconds, "quote")
    _fresh(account.observed_at, now, limits.max_account_age_seconds, "account")
    _decimal(quote.bid, "quote bid", positive=True)
    _decimal(quote.ask, "quote ask", positive=True)
    if quote.coin != order.coin or quote.bid > quote.ask:
        raise RiskError("quote must match order coin and bid must not exceed ask")
    _account_valid(account)
    for pending in account.open_orders:
        if pending.coin != order.coin and pending.coin not in account.marks:
            raise RiskError(f"missing mark for open order {pending.coin}")
    if any(pending.client_id.lower() == order.client_id.lower() for pending in account.open_orders):
        raise RiskError("client_id already belongs to an open order")
    mid = (quote.bid + quote.ask) / 2
    if abs(order.limit_price - mid) / mid > limits.max_price_deviation:
        raise RiskError("limit price deviation exceeds configured fraction of quote midpoint")

    position = account.positions.get(order.coin, ZERO)
    signed = order.quantity if order.side == "buy" else -order.quantity
    if order.reduce_only:
        if position == ZERO or signed * position >= ZERO or abs(signed) > abs(position):
            raise RiskError("reduce-only order must reduce an existing position without flipping")
        return
    if account.halted:
        raise RiskError("account halted: only reduce-only exits are allowed")
    if account.daily_pnl <= -limits.max_daily_loss_usd:
        raise RiskError("daily loss limit reached: only reduce-only exits are allowed")
    if order.quantity * max(order.limit_price, quote.ask) > limits.max_order_usd:
        raise RiskError("order notional exceeds max_order_usd")

    # Independent fills can arrive in either direction. Do not net resting buys
    # against resting sells or assume that pending exits will fill first.
    buys: dict[str, Decimal] = {}
    sells: dict[str, Decimal] = {}
    prices = dict(account.marks)
    prices[order.coin] = max(prices.get(order.coin, ZERO), quote.ask)
    for pending in (*account.open_orders, order):
        if pending.reduce_only:
            continue
        bucket = buys if pending.side == "buy" else sells
        bucket[pending.coin] = bucket.get(pending.coin, ZERO) + pending.quantity
        prices[pending.coin] = max(prices.get(pending.coin, ZERO), pending.limit_price)
    gross = ZERO
    for coin in set(account.positions) | set(buys) | set(sells):
        current = account.positions.get(coin, ZERO)
        worst_quantity = max(abs(current + buys.get(coin, ZERO)), abs(current - sells.get(coin, ZERO)))
        exposure = worst_quantity * prices.get(coin, ZERO)
        if coin == order.coin and exposure > limits.max_position_usd:
            raise RiskError("projected position exceeds max_position_usd including outstanding orders")
        gross += exposure
    if gross > limits.max_gross_usd:
        raise RiskError("projected gross exposure exceeds max_gross_usd including outstanding orders")


@dataclass(frozen=True)
class Fill:
    id: str
    coin: str
    side: Side
    quantity: Decimal
    price: Decimal
    fee: Decimal
    timestamp: datetime


@dataclass(frozen=True)
class Position:
    quantity: Decimal = ZERO
    avg_price: Decimal = ZERO
    realized_pnl: Decimal = ZERO

    def apply_fill(self, fill: Fill) -> Position:
        """Apply a validated fill, with fees charged on opening and closing."""
        _fill_valid(fill)
        signed = fill.quantity if fill.side == "buy" else -fill.quantity
        quantity = self.quantity + signed
        realized = self.realized_pnl - fill.fee
        if self.quantity == ZERO or self.quantity * signed > ZERO:
            average = (abs(self.quantity) * self.avg_price + fill.quantity * fill.price) / abs(quantity)
        else:
            closed = min(abs(self.quantity), fill.quantity)
            direction = Decimal(1) if self.quantity > ZERO else Decimal(-1)
            realized += (fill.price - self.avg_price) * closed * direction
            if quantity == ZERO:
                average = ZERO
            elif quantity * self.quantity < ZERO:
                average = fill.price
            else:
                average = self.avg_price
        return Position(quantity, average, realized)


def _fill_valid(fill: Fill) -> None:
    if not isinstance(fill.id, str) or not fill.id:
        raise RiskError("fill id must be nonempty")
    _coin(fill.coin)
    if fill.side not in ("buy", "sell"):
        raise RiskError("fill side must be buy or sell")
    _decimal(fill.quantity, "fill quantity", positive=True)
    _decimal(fill.price, "fill price", positive=True)
    # Negative fees are exchange rebates and increase realized P&L.
    _decimal(fill.fee, "fill fee")
    _aware(fill.timestamp, "fill timestamp")


class Ledger:
    """In-memory research accounting. Live positions require exchange reconciliation."""

    def __init__(self) -> None:
        self._positions: dict[str, Position] = {}
        self._fills: dict[tuple[str, str], Fill] = {}
        self._daily: dict[date, Decimal] = {}
        self._last_timestamp: datetime | None = None

    @property
    def positions(self) -> Mapping[str, Position]:
        return MappingProxyType(self._positions)

    def record_fill(self, fill: Fill) -> bool:
        """Return False for an identical replay; reject conflicting IDs or time reversal."""
        _fill_valid(fill)
        key = (fill.coin, fill.id)
        if key in self._fills:
            if self._fills[key] != fill:
                raise RiskError("conflicting duplicate fill")
            return False
        if self._last_timestamp is not None and fill.timestamp < self._last_timestamp:
            raise RiskError("fills must be supplied in chronological order")
        previous = self._positions.get(fill.coin, Position())
        position = previous.apply_fill(fill)
        day = fill.timestamp.astimezone(UTC).date()
        self._daily[day] = self._daily.get(day, ZERO) + position.realized_pnl - previous.realized_pnl
        self._positions[fill.coin] = position
        self._fills[key] = fill
        self._last_timestamp = fill.timestamp
        return True

    def daily_pnl(self, now: datetime) -> Decimal:
        _aware(now, "now")
        return self._daily.get(now.astimezone(UTC).date(), ZERO)
