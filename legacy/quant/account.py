"""Read-only perpetual account snapshots and bounded clock evidence."""

from __future__ import annotations

import math
import re
import time
from collections.abc import Callable
from dataclasses import dataclass
from datetime import UTC, date, datetime
from decimal import Decimal, InvalidOperation
from enum import StrEnum
from typing import cast

from quant.data import ENDPOINTS, _post
from quant.risk import Account, Order


class AccountSnapshotError(ValueError):
    """Account data or its timing cannot safely authorize an order."""


class Venue(StrEnum):
    DEFAULT = "default"
    XYZ = "xyz"

    @property
    def dex(self) -> str:
        return "" if self is Venue.DEFAULT else self.value


def _decimal(value: object, name: str, *, positive: bool = False) -> Decimal:
    if not isinstance(value, (str, Decimal)):
        raise AccountSnapshotError(f"{name} must be a decimal string or Decimal")
    try:
        number = Decimal(value)
    except InvalidOperation:
        raise AccountSnapshotError(f"{name} must be finite") from None
    if (
        not number.is_finite()
        or len(number.as_tuple().digits) > 24
        or abs(number.adjusted()) > 24
        or (positive and number <= 0)
    ):
        raise AccountSnapshotError(f"{name} must be finite, bounded and positive where required")
    return number


def _object(value: object, required: str, optional: str = "") -> dict[str, object]:
    if (
        not isinstance(value, dict)
        or not set(required.split()) <= set(value)
        or set(value) - set(required.split()) - set(optional.split())
    ):
        raise AccountSnapshotError(f"Malformed account fields; required: {required}; optional: {optional}")
    return cast(dict[str, object], value)


def _array(value: object) -> list[object]:
    if not isinstance(value, list):
        raise AccountSnapshotError("Expected account array")
    return value


def _symbol(value: object, venue: Venue) -> str:
    prefix = f"{venue.dex}:" if venue.dex else ""
    if not isinstance(value, str) or re.fullmatch(prefix + r"[A-Za-z0-9][A-Za-z0-9_-]{0,31}", value) is None:
        raise AccountSnapshotError(f"Expected a {venue.value} perpetual symbol")
    return value


def _aware(value: datetime) -> None:
    if not isinstance(value, datetime) or value.tzinfo is None or value.utcoffset() is None:
        raise AccountSnapshotError("Account timestamps must be timezone-aware")


def _binding(network: str, address: str) -> str:
    if (
        not isinstance(network, str)
        or network not in ENDPOINTS
        or not isinstance(address, str)
        or re.fullmatch(r"0x[0-9a-fA-F]{40}", address) is None
    ):
        raise AccountSnapshotError("Expected mainnet/testnet and a hexadecimal trading account address")
    return address.lower()


@dataclass(frozen=True)
class DailyBaseline:
    """Operator-attested midnight equity and complete net transfers through a snapshot."""

    network: str
    account_address: str
    day: date
    opening_equity: Decimal
    net_transfers: Decimal
    transfers_through: datetime
    venue: Venue = Venue.DEFAULT

    def pnl(self, equity: Decimal, at: datetime, network: str, address: str) -> Decimal:
        _aware(self.transfers_through)
        if (self.network, _binding(self.network, self.account_address)) != (network, address):
            raise AccountSnapshotError("Daily baseline account/network binding mismatch")
        if self.day != at.astimezone(UTC).date():
            raise AccountSnapshotError("Daily baseline must cover the snapshot UTC day")
        if self.transfers_through != at:
            raise AccountSnapshotError("Net transfers must cover exactly the exchange snapshot timestamp")
        opening = _decimal(self.opening_equity, "opening equity")
        if opening < 0:
            raise AccountSnapshotError("Opening equity must be nonnegative")
        transfers = _decimal(self.net_transfers, "net transfers")
        return equity - opening - transfers


@dataclass(frozen=True)
class ClockEvidence:
    exchange_at: datetime
    received_at: datetime
    monotonic_at: float

    def check(self, *, now: datetime, monotonic_now: float, maximum_age: int) -> None:
        _aware(now)
        _aware(self.exchange_at)
        _aware(self.received_at)
        if (
            type(maximum_age) is not int
            or maximum_age <= 0
            or not math.isfinite(monotonic_now)
            or not math.isfinite(self.monotonic_at)
        ):
            raise AccountSnapshotError("Invalid clock limits or monotonic evidence")
        elapsed = monotonic_now - self.monotonic_at
        wall_elapsed = (now - self.received_at).total_seconds()
        if elapsed < 0 or elapsed > maximum_age or abs(wall_elapsed - elapsed) > 0.5:
            raise AccountSnapshotError("Clock evidence stale or wall clock changed relative to monotonic time")
        if abs((self.received_at - self.exchange_at).total_seconds()) > 2:
            raise AccountSnapshotError("Exchange clock differs by more than 2 seconds")


@dataclass(frozen=True)
class AccountSnapshot:
    network: str
    account_address: str
    account: Account
    clock: ClockEvidence
    started_at: datetime
    withdrawable: Decimal | None = None
    opening_equity: Decimal | None = None
    venue: Venue = Venue.DEFAULT
    has_unidentified_orders: bool = False

    def check(self, *, network: str, address: str, now: datetime, maximum_age: int) -> None:
        if (self.network, self.account_address) != (network, _binding(network, address)):
            raise AccountSnapshotError("Account snapshot network/account binding mismatch")
        self.clock.check(now=now, monotonic_now=time.monotonic(), maximum_age=maximum_age)
        if now.astimezone(UTC).date() != self.clock.exchange_at.astimezone(UTC).date():
            raise AccountSnapshotError("Account snapshot crossed the UTC daily-loss boundary")


def _timestamp(value: object) -> datetime:
    if type(value) is not int or not 0 <= value <= 253402300799999:
        raise AccountSnapshotError("Exchange timestamp must be a nonnegative epoch millisecond integer")
    return datetime.fromtimestamp(value / 1000, UTC)


@dataclass(frozen=True)
class _NativeState:
    equity: Decimal
    positions: dict[str, Decimal]
    marks: dict[str, Decimal]
    at: datetime
    withdrawable: Decimal


def _state(value: object, venue: Venue) -> _NativeState:
    root = _object(
        value, "assetPositions crossMaintenanceMarginUsed crossMarginSummary marginSummary time withdrawable"
    )
    if _decimal(root["crossMaintenanceMarginUsed"], "crossMaintenanceMarginUsed") < 0:
        raise AccountSnapshotError("crossMaintenanceMarginUsed must be nonnegative")
    withdrawable = _decimal(root["withdrawable"], "withdrawable")
    if withdrawable < 0:
        raise AccountSnapshotError("withdrawable must be nonnegative")
    equity = Decimal(0)
    total_notional = Decimal(0)
    for name in ("crossMarginSummary", "marginSummary"):
        summary = _object(root[name], "accountValue totalMarginUsed totalNtlPos totalRawUsd")
        for key, item in summary.items():
            parsed = _decimal(item, key)
            if key in ("totalMarginUsed", "totalNtlPos") and parsed < 0:
                raise AccountSnapshotError(f"{key} must be nonnegative")
        if name == "marginSummary":
            equity = _decimal(summary["accountValue"], "equity", positive=True)
            total_notional = _decimal(summary["totalNtlPos"], "total position value")
    positions: dict[str, Decimal] = {}
    marks: dict[str, Decimal] = {}
    position_total = Decimal(0)
    for raw in _array(root["assetPositions"]):
        envelope = _object(raw, "position type")
        if envelope["type"] != "oneWay":
            raise AccountSnapshotError("Unsupported position mode")
        row = _object(
            envelope["position"],
            "coin cumFunding entryPx leverage liquidationPx marginUsed maxLeverage "
            "positionValue returnOnEquity szi unrealizedPnl",
        )
        symbol = _symbol(row["coin"], venue)
        if symbol in positions:
            raise AccountSnapshotError("Duplicate position symbol")
        size = _decimal(row["szi"], "position size")
        value = _decimal(row["positionValue"], "position value")
        if not size or value <= 0:
            raise AccountSnapshotError("Position must have nonzero size and positive value")
        for key in ("entryPx", "liquidationPx"):
            if row[key] is not None:
                _decimal(row[key], key, positive=True)
        for key in ("marginUsed", "returnOnEquity", "unrealizedPnl"):
            _decimal(row[key], key)
        for item in _object(row["cumFunding"], "allTime sinceChange sinceOpen").values():
            _decimal(item, "cumulative funding")
        leverage = _object(row["leverage"], "type value", "rawUsd")
        if (
            leverage["type"] not in ("cross", "isolated")
            or type(leverage["value"]) is not int
            or leverage["value"] <= 0
        ):
            raise AccountSnapshotError("Malformed leverage")
        if "rawUsd" in leverage:
            _decimal(leverage["rawUsd"], "isolated raw USD")
        if type(row["maxLeverage"]) is not int or row["maxLeverage"] <= 0:
            raise AccountSnapshotError("Malformed maximum leverage")
        positions[symbol] = size
        marks[symbol] = value / abs(size)
        position_total += value
    if position_total != total_notional:
        raise AccountSnapshotError("Account position total does not match the complete position list")
    return _NativeState(equity, positions, marks, _timestamp(root["time"]), withdrawable)


def _orders(value: object, *, at: datetime, venue: Venue) -> tuple[Order, ...]:
    orders: list[Order] = []
    seen_oids: set[int] = set()
    seen_cloids: set[str] = set()
    for raw in _array(value):
        row = _object(
            raw,
            "coin isPositionTpsl isTrigger limitPx oid orderType origSz reduceOnly side sz timestamp "
            "triggerCondition triggerPx",
            "cloid children tif",
        )
        symbol = _symbol(row["coin"], venue)
        oid = row["oid"]
        if type(oid) is not int or not 0 <= oid < 2**64 or oid in seen_oids:
            raise AccountSnapshotError("Invalid or duplicate exchange order ID")
        seen_oids.add(oid)
        if row["side"] not in ("B", "A") or type(row["reduceOnly"]) is not bool:
            raise AccountSnapshotError("Malformed order side or reduceOnly")
        # Conditional children and TP/SL need different exposure semantics. Never discard them.
        if (
            row["isTrigger"] is not False
            or row["isPositionTpsl"] is not False
            or row["orderType"] != "Limit"
            or row["triggerCondition"] != "N/A"
            or _decimal(row["triggerPx"], "trigger price") != 0
            or row.get("children", []) != []
            or row.get("tif", "Gtc") not in (None, "Gtc", "Alo")
        ):
            raise AccountSnapshotError("Unsupported conditional or non-limit open order")
        if _timestamp(row["timestamp"]) > at:
            raise AccountSnapshotError("Open order timestamp is in the future")
        size = _decimal(row["sz"], "remaining size", positive=True)
        if size > _decimal(row["origSz"], "original size", positive=True):
            raise AccountSnapshotError("Remaining order size exceeds original size")
        cloid = row.get("cloid")
        if cloid is None:
            # Local exposure identity only; never submit or reconcile this synthetic ID.
            cloid = f"0x{oid:032x}"
        if not isinstance(cloid, str) or re.fullmatch(r"0x[0-9a-fA-F]{32}", cloid) is None:
            raise AccountSnapshotError("Malformed client order ID")
        if cloid.lower() in seen_cloids:
            raise AccountSnapshotError("Duplicate open-order client ID")
        seen_cloids.add(cloid.lower())
        orders.append(
            Order(
                cloid.lower(),
                symbol,
                "buy" if row["side"] == "B" else "sell",
                size,
                _decimal(row["limitPx"], "limit price", positive=True),
                row["reduceOnly"],
            )
        )
    return tuple(sorted(orders, key=lambda order: order.client_id))


@dataclass(frozen=True)
class _Observation:
    equity: Decimal
    withdrawable: Decimal
    positions: dict[str, Decimal]
    marks: dict[str, Decimal]
    orders: tuple[Order, ...]
    clock: ClockEvidence
    started_at: datetime
    has_unidentified_orders: bool


def _read_account(network: str, address: str, selected: Venue) -> _Observation:
    started = datetime.now(UTC)
    tick = time.monotonic()

    def query(kind: str) -> object:
        payload: dict[str, object] = {"type": kind}
        if kind != "allMids":
            payload["user"] = address
        if kind in ("clearinghouseState", "frontendOpenOrders", "allMids"):
            payload["dex"] = selected.dex
        try:
            return _post(network, payload)
        except Exception:
            raise AccountSnapshotError("Public account request failed; no snapshot available") from None

    mode = query("userAbstraction")
    if mode not in ("disabled", "default"):
        raise AccountSnapshotError("Only segregated accounts are supported; abstraction must be disabled/default")
    first = _state(query("clearinghouseState"), selected)
    raw_orders = query("frontendOpenOrders")
    mids = query("allMids")
    repeated_orders = query("frontendOpenOrders")
    latest = _state(query("clearinghouseState"), selected)
    exchange_at = latest.at
    if query("userAbstraction") != mode:
        raise AccountSnapshotError("Account abstraction changed during snapshot acquisition")
    received = datetime.now(UTC)
    elapsed = time.monotonic() - tick
    if not 0 <= elapsed <= 5 or abs((received - started).total_seconds() - elapsed) > 0.5:
        raise AccountSnapshotError("Account request exceeded 5 seconds or local clock jumped")
    if first.at > exchange_at or abs((first.at - started).total_seconds()) > 2:
        raise AccountSnapshotError("Initial exchange timestamp stale or reversed")
    clock = ClockEvidence(exchange_at, received, tick + elapsed)
    clock.check(now=received, monotonic_now=tick + elapsed, maximum_age=5)
    orders = _orders(raw_orders, at=exchange_at, venue=selected)
    if latest.positions != first.positions or orders != _orders(repeated_orders, at=exchange_at, venue=selected):
        raise AccountSnapshotError("Account exposure changed during snapshot; retry read-only acquisition")
    # A synthetic client ID is suitable for risk accounting, but cannot prove order identity.
    has_unidentified_orders = any(
        row.get("cloid") is None
        for batch in (raw_orders, repeated_orders)
        for row in cast(list[dict[str, object]], batch)
    )
    if not isinstance(mids, dict):
        raise AccountSnapshotError("Malformed midpoint response")
    for symbol in set(latest.positions) | {order.coin for order in orders}:
        if symbol not in mids:
            raise AccountSnapshotError(f"Missing public valuation for {symbol}")
        latest.marks[symbol] = max(
            latest.marks.get(symbol, Decimal(0)), _decimal(mids[symbol], "midpoint", positive=True)
        )
    return _Observation(
        latest.equity,
        min(first.withdrawable, latest.withdrawable),
        latest.positions,
        latest.marks,
        orders,
        clock,
        started,
        has_unidentified_orders,
    )


def read_native_equity(*, network: str, account_address: str) -> tuple[Decimal, ClockEvidence]:
    """Read validated default-venue equity without constructing a risk snapshot."""
    observed = _read_account(network, _binding(network, account_address), Venue.DEFAULT)
    return observed.equity, observed.clock


def load_account_snapshot(
    *,
    network: str,
    account_address: str,
    baseline: Callable[[datetime], DailyBaseline],
    venue: Venue | str = Venue.DEFAULT,
) -> AccountSnapshot:
    """Fetch one venue's exposure publicly; callback attests daily accounting coverage."""
    try:
        selected = Venue(venue)
    except ValueError:
        allowed = ", ".join(Venue)
        raise AccountSnapshotError(f"Unknown venue; allowed values: {allowed}") from None
    address = _binding(network, account_address)
    if not callable(baseline):
        raise AccountSnapshotError("A daily baseline provider is required")
    observed = _read_account(network, address, selected)
    exchange_at = observed.clock.exchange_at
    day_baseline = baseline(exchange_at)
    if not isinstance(day_baseline, DailyBaseline):
        raise AccountSnapshotError("Daily baseline provider must return a DailyBaseline")
    if day_baseline.venue is not selected:
        raise AccountSnapshotError("Daily baseline venue binding mismatch")
    pnl = day_baseline.pnl(observed.equity, exchange_at, network, address)
    account = Account(observed.equity, observed.positions, observed.orders, observed.marks, pnl, observed.started_at)
    return AccountSnapshot(
        network,
        address,
        account,
        observed.clock,
        observed.started_at,
        observed.withdrawable,
        day_baseline.opening_equity,
        selected,
        observed.has_unidentified_orders,
    )
