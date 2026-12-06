"""Controlled SDK boundary. This module does not provide an autonomous trading runner."""

from __future__ import annotations

import fcntl
import json
import math
import os
import re
import sqlite3
import uuid
from collections.abc import Callable, Mapping
from dataclasses import dataclass, field
from datetime import UTC, date, datetime, timedelta
from decimal import Decimal, InvalidOperation
from pathlib import Path
from typing import Literal, Protocol, cast

from hyperliquid.utils.signing import OrderRequest, OrderType, order_request_to_order_wire
from hyperliquid.utils.types import Cloid

from quant.account import (
    AccountSnapshot,
    AccountSnapshotError,
    DailyBaseline,
    Venue,
    _decimal,
    _symbol,
    load_account_snapshot,
)
from quant.risk import Account, Instrument, Order, Quote, RiskLimits, check_order

TimeInForce = Literal["Ioc", "Gtc"]


class Exchange(Protocol):
    network: str
    account_address: str

    def order(
        self,
        name: str,
        is_buy: bool,
        sz: float,
        limit_px: float,
        order_type: OrderType,
        reduce_only: bool,
        cloid: Cloid,
    ) -> object: ...

    def schedule_cancel(self, time: int | None) -> object: ...

    def cancel_by_cloid(self, name: str, cloid: Cloid) -> object: ...


class OrderInfo(Protocol):
    base_url: str

    def query_order_by_cloid(self, user: str, cloid: Cloid) -> object: ...


@dataclass(frozen=True)
class Submission:
    client_id: str
    submitted_at: datetime
    response: dict[str, object]
    outcome: Literal["resting", "filled"]


class SubmissionError(RuntimeError):
    """An execution precondition failed or the outcome requires reconciliation."""


class OrderRejected(SubmissionError):
    """The exchange explicitly rejected the order."""


@dataclass(frozen=True)
class RiskContext:
    instrument: Instrument
    quote: Quote
    account: Account
    limits: RiskLimits
    snapshot: AccountSnapshot | None = None


def _binding(network: str, account_address: str) -> str:
    if network not in {"testnet", "mainnet"}:
        raise ValueError("network must be testnet or mainnet")
    if re.fullmatch(r"0x[0-9a-fA-F]{40}", account_address) is None:
        raise ValueError("account_address must be a 42-character hexadecimal address")
    return account_address.lower()


def _aware(now: datetime) -> None:
    if now.tzinfo is None or now.utcoffset() is None:
        raise ValueError("now must be timezone-aware")


def _object(value: object, name: str, keys: set[str]) -> dict[str, object]:
    if not isinstance(value, dict) or set(value) != keys:
        raise SubmissionError(f"Malformed {name}: expected fields {', '.join(sorted(keys))}")
    return cast(dict[str, object], value)


def _positive_text(value: object, name: str) -> None:
    if not isinstance(value, str):
        raise SubmissionError(f"Malformed {name}: expected positive decimal string")
    try:
        parsed = Decimal(value)
    except InvalidOperation:
        raise SubmissionError(f"Malformed {name}: expected positive decimal string") from None
    if not parsed.is_finite() or parsed <= 0:
        raise SubmissionError(f"Malformed {name}: expected positive decimal string")


def _order_response(response: object, order: Order) -> tuple[Literal["resting", "filled"], dict[str, object]]:
    root = _object(response, "exchange response", {"status", "response"})
    if root["status"] == "err" and isinstance(root["response"], str):
        raise OrderRejected("Exchange rejected the request")
    if root["status"] != "ok":
        raise SubmissionError("Malformed exchange status")
    envelope = _object(root["response"], "order response", {"type", "data"})
    if envelope["type"] != "order":
        raise SubmissionError("Malformed response type: expected order")
    data = _object(envelope["data"], "order response data", {"statuses"})
    statuses = data["statuses"]
    if not isinstance(statuses, list) or len(statuses) != 1:
        raise SubmissionError("Malformed statuses: expected exactly one order result")
    result = statuses[0]
    if isinstance(result, dict) and set(result) == {"error"} and isinstance(result["error"], str):
        raise OrderRejected("Exchange rejected the order")
    if isinstance(result, dict) and set(result) == {"resting"}:
        resting = result["resting"]
        if isinstance(resting, dict) and set(resting) in ({"oid"}, {"oid", "cloid"}):
            detail = cast(dict[str, object], resting)
            outcome: Literal["resting", "filled"] = "resting"
        else:
            raise SubmissionError("Malformed resting order")
    elif isinstance(result, dict) and set(result) == {"filled"}:
        filled = result["filled"]
        if not isinstance(filled, dict) or set(filled) not in (
            {"oid", "totalSz", "avgPx"},
            {"oid", "totalSz", "avgPx", "cloid"},
        ):
            raise SubmissionError("Malformed filled order")
        detail = cast(dict[str, object], filled)
        _positive_text(detail["totalSz"], "filled size")
        _positive_text(detail["avgPx"], "fill price")
        if Decimal(str(detail["totalSz"])) > order.quantity:
            raise SubmissionError("Filled quantity exceeds requested quantity")
        fill_price = Decimal(str(detail["avgPx"]))
        if (order.side == "buy" and fill_price > order.limit_price) or (
            order.side == "sell" and fill_price < order.limit_price
        ):
            raise SubmissionError("Fill price violates requested limit")
        outcome = "filled"
    else:
        raise SubmissionError("Malformed per-order result")
    if type(detail["oid"]) is not int or detail["oid"] < 0:
        raise SubmissionError("Malformed order id")
    if "cloid" in detail and detail["cloid"] != order.client_id.lower():
        raise SubmissionError("Returned client order ID does not match intent")
    return outcome, root


def _sdk_decimal(value: Decimal, name: str) -> float:
    converted = float(value)
    if not math.isfinite(converted) or converted <= 0 or Decimal(str(converted)) != value:
        raise SubmissionError(f"{name} cannot be represented exactly by the Hyperliquid SDK")
    return converted


@dataclass(repr=False)
class _ExchangeClient:
    network: str
    account_address: str
    _sdk: Exchange = field(repr=False)

    def __repr__(self) -> str:
        return f"ExchangeClient(network={self.network!r})"

    def order(
        self,
        name: str,
        is_buy: bool,
        sz: float,
        limit_px: float,
        order_type: OrderType,
        reduce_only: bool,
        cloid: Cloid,
    ) -> object:
        return self._sdk.order(name, is_buy, sz, limit_px, order_type, reduce_only, cloid)

    def schedule_cancel(self, time: int | None) -> object:
        return self._sdk.schedule_cancel(time)

    def cancel_by_cloid(self, name: str, cloid: Cloid) -> object:
        return self._sdk.cancel_by_cloid(name, cloid)


def create_exchange(*, network: str, account_address: str, timeout_seconds: float = 10) -> Exchange:
    """Read the API-wallet key from the environment; never include it in repr or error text."""
    address = _binding(network, account_address)
    if isinstance(timeout_seconds, bool) or not math.isfinite(timeout_seconds) or not 0 < timeout_seconds <= 30:
        raise ValueError("timeout_seconds must be finite, positive and at most 30")
    key = os.environ.get("HYPERLIQUID_PRIVATE_KEY")
    if not key:
        raise SubmissionError("HYPERLIQUID_PRIVATE_KEY is required for an execution client")
    from eth_account import Account as EthereumAccount
    from hyperliquid.exchange import Exchange as SdkExchange
    from hyperliquid.utils import constants

    # The SDK's default _post_action logs the entire signed payload at root DEBUG.
    # Keep its signing/serialization and replace only that logging transport shim.
    class QuietExchange(SdkExchange):  # type: ignore[misc]
        def _post_action(self, action: object, signature: object, nonce: int) -> object:
            return self.post(
                "/exchange",
                {
                    "action": action,
                    "nonce": nonce,
                    "signature": signature,
                    "vaultAddress": self.vault_address,
                    "expiresAfter": self.expires_after,
                },
            )

    try:
        wallet = EthereumAccount.from_key(key)
    except (ValueError, TypeError):
        raise SubmissionError("HYPERLIQUID_PRIVATE_KEY is invalid") from None
    base_url = constants.TESTNET_API_URL if network == "testnet" else constants.MAINNET_API_URL
    try:
        sdk = QuietExchange(wallet, base_url=base_url, account_address=address, timeout=timeout_seconds)
    except Exception:
        raise SubmissionError("Could not initialize exchange metadata; no order was sent") from None
    return _ExchangeClient(network, address, cast(Exchange, sdk))


# This key is reserved so session equity can never resolve as an attested daily baseline.
_DEFAULT_SESSION_KEY = "hyperliquid:session"
_DAEMON_SCHEMA_VERSION = 1
_DAEMON_SCHEMA = {
    "venue_state": """CREATE TABLE venue_state (
        venue TEXT PRIMARY KEY NOT NULL, state_json TEXT NOT NULL)""",
    "daily_baselines": """CREATE TABLE daily_baselines (
        venue TEXT NOT NULL, day TEXT NOT NULL, opening_equity TEXT NOT NULL,
        net_transfers TEXT NOT NULL, transfers_through TEXT NOT NULL, PRIMARY KEY (venue, day))""",
    "daemon_events": """CREATE TABLE daemon_events (
        id INTEGER PRIMARY KEY, venue TEXT NOT NULL, occurred_at TEXT NOT NULL, kind TEXT NOT NULL,
        details_json TEXT NOT NULL)""",
}


@dataclass(frozen=True)
class DaemonEvent:
    id: int
    venue: str
    occurred_at: datetime
    kind: str
    details: dict[str, object]


def _encode_exposure(orders: tuple[Order, ...], positions: Mapping[str, Decimal]) -> tuple[str, str]:
    # Integer ratios represent equal Decimal values identically, regardless of scale or context.
    encoded_orders = {}
    for order in orders:
        if (
            re.fullmatch(r"0x[0-9a-f]{32}", order.client_id) is None
            or order.client_id in encoded_orders
            or order.side not in ("buy", "sell")
            or type(order.reduce_only) is not bool
        ):
            raise SubmissionError("Invalid expected order identity or attributes")
        encoded_orders[order.client_id] = (
            _symbol(order.coin, Venue.DEFAULT),
            order.side,
            _decimal(order.quantity, "remaining quantity", positive=True).as_integer_ratio(),
            _decimal(order.limit_price, "limit price", positive=True).as_integer_ratio(),
            order.reduce_only,
        )
    encoded_positions = {}
    for coin, size in positions.items():
        quantity = _decimal(size, "position size")
        if not quantity:
            raise SubmissionError("Expected positions must have nonzero size")
        encoded_positions[_symbol(coin, Venue.DEFAULT)] = quantity.as_integer_ratio()
    return json.dumps(encoded_orders, sort_keys=True), json.dumps(encoded_positions, sort_keys=True)


@dataclass(frozen=True)
class VenueAdoption:
    snapshot: AccountSnapshot | None
    halt_reason: str | None = None

    @property
    def ready(self) -> bool:
        return self.snapshot is not None and self.halt_reason is None


class OrderJournal:
    """Account-bound intent records with one owner per journal file."""

    def __init__(self, path: Path, *, network: str, account_address: str, daemon: bool = False) -> None:
        self.network = network
        self.account_address = _binding(network, account_address)
        self._daemon = daemon
        self._lock = path.with_suffix(path.suffix + ".lock").open("a+b")
        try:
            fcntl.flock(self._lock.fileno(), fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            self._lock.close()
            raise SubmissionError("Another process owns this order journal") from None
        try:
            self._connection = sqlite3.connect(path, timeout=5)
        except sqlite3.Error:
            self._lock.close()
            raise
        try:
            with self._connection:
                initialize_daemon = daemon and self._prepare_daemon_schema()
                legacy = self._connection.execute(
                    "SELECT name FROM sqlite_master WHERE type='table' AND name='orders'"
                ).fetchone()
                if legacy is not None:
                    raise SubmissionError(
                        "Legacy unbound journal requires manual reconciliation; preserve it and use a new path"
                    )
                self._connection.execute(
                    "CREATE TABLE IF NOT EXISTS binding (id INTEGER PRIMARY KEY CHECK(id=1), "
                    "network TEXT NOT NULL, account TEXT NOT NULL, reconciled_at TEXT)"
                )
                if not daemon or initialize_daemon:
                    self._connection.execute(
                        "INSERT OR IGNORE INTO binding(id, network, account) VALUES(1, ?, ?)",
                        (network, self.account_address),
                    )
                bound = self._connection.execute("SELECT network, account FROM binding WHERE id=1").fetchone()
                if bound != (network, self.account_address):
                    raise SubmissionError("Journal network/account binding mismatch")
                self._connection.execute("""CREATE TABLE IF NOT EXISTS intents (
                    client_id TEXT PRIMARY KEY, created_at TEXT NOT NULL, coin TEXT NOT NULL,
                    request_json TEXT NOT NULL,
                    status TEXT NOT NULL CHECK(status IN ('pending','accepted','unknown','rejected','reconciled')),
                    response_json TEXT)""")
                self._connection.execute(
                    "CREATE TABLE IF NOT EXISTS btc_halt (id INTEGER PRIMARY KEY CHECK(id=1), reason TEXT NOT NULL)"
                )
                self._connection.execute("""CREATE TABLE IF NOT EXISTS halt_events (
                    id INTEGER PRIMARY KEY,
                    event TEXT NOT NULL CHECK(event IN ('halt', 'release')),
                    recorded_at TEXT NOT NULL,
                    reason TEXT,
                    CHECK((event='halt' AND reason IS NOT NULL AND length(trim(reason)) > 0)
                          OR (event='release' AND reason IS NULL)))""")
                self._connection.execute("""CREATE TABLE IF NOT EXISTS default_venue_adoption (
                    id INTEGER PRIMARY KEY CHECK(id=1),
                    expected_orders TEXT NOT NULL,
                    expected_positions TEXT NOT NULL,
                    halt_reason TEXT)""")
                self._connection.execute("INSERT OR IGNORE INTO default_venue_adoption VALUES(1, '{}', '{}', NULL)")
                if initialize_daemon:
                    for statement in _DAEMON_SCHEMA.values():
                        self._connection.execute(statement)
                    self._connection.execute(f"PRAGMA user_version = {_DAEMON_SCHEMA_VERSION}")
        except Exception:
            self.close()
            raise

    def btc_halt_reason(self) -> str | None:
        row = self._connection.execute("SELECT reason FROM btc_halt WHERE id=1").fetchone()
        return str(row[0]) if row is not None else None

    def halt_btc(self, reason: str) -> None:
        with self._connection:
            self._connection.execute("INSERT OR IGNORE INTO btc_halt VALUES(1, ?)", (reason,))

    def _latest_halt_event(self) -> tuple[str, datetime] | None:
        try:
            row = self._connection.execute(
                "SELECT event, recorded_at FROM halt_events ORDER BY id DESC LIMIT 1"
            ).fetchone()
            if row is None:
                return None
            event, timestamp = row
            if event not in ("halt", "release") or not isinstance(timestamp, str):
                raise ValueError("Invalid halt event")
            at = datetime.fromisoformat(timestamp)
            _aware(at)
        except (sqlite3.Error, ValueError):
            raise SubmissionError("Cannot verify journal halt state") from None
        return event, at

    def halt(self, reason: str) -> None:
        """Persist a stop before allowing any further exposure increases."""
        if not isinstance(reason, str) or not reason.strip():
            raise ValueError("Halt requires a reason")
        with self._connection:
            self._connection.execute(
                "INSERT INTO halt_events(event, recorded_at, reason) VALUES('halt', ?, ?)",
                (datetime.now(UTC).isoformat(), reason.strip()),
            )

    def release_halt(self, snapshot: AccountSnapshot, *, maximum_age: int) -> None:
        """Explicitly release a stop using fresh authoritative account state."""
        latest = self._latest_halt_event()
        if latest is None or latest[0] != "halt":
            raise SubmissionError("No active journal halt to release")
        if self.unresolved():
            raise SubmissionError("Unresolved intent: reconcile before releasing the journal halt")
        now = datetime.now(UTC)
        try:
            snapshot.check(network=self.network, address=self.account_address, now=now, maximum_age=maximum_age)
            _aware(snapshot.started_at)
        except AccountSnapshotError as error:
            raise SubmissionError(str(error)) from None
        if not snapshot.started_at <= snapshot.clock.received_at <= now or (
            snapshot.account.observed_at != snapshot.started_at
        ):
            raise SubmissionError("Inconsistent account snapshot timing")
        self.assert_snapshot_after_reconciliation(snapshot)
        if min(snapshot.started_at, snapshot.clock.exchange_at) <= latest[1]:
            raise SubmissionError("Refresh account snapshot after the halt")
        with self._connection:
            self._connection.execute(
                "INSERT INTO halt_events(event, recorded_at) VALUES('release', ?)", (now.isoformat(),)
            )

    def _prepare_daemon_schema(self) -> bool:
        # sqlite3 does not implicitly begin a transaction for DDL.
        self._connection.execute("BEGIN IMMEDIATE")
        (version,) = self._connection.execute("PRAGMA user_version").fetchone()
        tables = {row[0] for row in self._connection.execute("SELECT name FROM sqlite_schema WHERE type='table'")}
        if version == 0 and not self._connection.execute("SELECT 1 FROM sqlite_schema LIMIT 1").fetchone():
            return True
        if version != _DAEMON_SCHEMA_VERSION or tables != {
            "binding",
            "intents",
            "btc_halt",
            "halt_events",
            "default_venue_adoption",
            *_DAEMON_SCHEMA,
        }:
            raise SubmissionError("Unsupported daemon journal schema; preserve it and use a new path")
        return False

    def _require_daemon_venue(self, venue: str) -> None:
        if not self._daemon:
            raise SubmissionError("Daemon journal mode is required")
        if venue == _DEFAULT_SESSION_KEY:
            raise ValueError("Reserved session baseline storage")
        if not venue or venue.strip() != venue:
            raise ValueError("Expected a nonempty venue identifier without surrounding whitespace")

    def save_venue_state(self, venue: str, state: dict[str, object]) -> None:
        self._require_daemon_venue(venue)
        encoded = json.dumps(state, allow_nan=False)
        with self._connection:
            self._connection.execute(
                "INSERT INTO venue_state VALUES (?, ?) ON CONFLICT(venue) DO UPDATE SET state_json=excluded.state_json",
                (venue, encoded),
            )

    def venue_state(self, venue: str) -> dict[str, object] | None:
        self._require_daemon_venue(venue)
        row = self._connection.execute("SELECT state_json FROM venue_state WHERE venue=?", (venue,)).fetchone()
        return None if row is None else cast(dict[str, object], json.loads(row[0]))

    def default_venue_session(self, day: date) -> tuple[Decimal, datetime] | None:
        self._require_daemon_venue("hyperliquid")
        row = self._connection.execute(
            "SELECT opening_equity, transfers_through FROM daily_baselines WHERE venue=? AND day=?",
            (_DEFAULT_SESSION_KEY, day.isoformat()),
        ).fetchone()
        return None if row is None else (Decimal(row[0]), datetime.fromisoformat(row[1]))

    def save_daily_baseline(self, venue: str, baseline: DailyBaseline) -> None:
        """Keep opening equity fixed and permit only forward transfer coverage."""
        self._require_daemon_venue(venue)
        _aware(baseline.transfers_through)
        through = baseline.transfers_through.astimezone(UTC)
        if (baseline.network, _binding(baseline.network, baseline.account_address)) != (
            self.network,
            self.account_address,
        ):
            raise SubmissionError("Daily baseline account/network binding mismatch")
        if (
            baseline.day != through.date()
            or not baseline.opening_equity.is_finite()
            or baseline.opening_equity < 0
            or not baseline.net_transfers.is_finite()
        ):
            raise ValueError("Invalid daily baseline")
        with self._connection:
            self._connection.execute("BEGIN IMMEDIATE")
            existing = self.daily_baseline(venue, baseline.day)
            if existing is not None:
                if (
                    baseline.opening_equity != existing.opening_equity
                    or through < existing.transfers_through
                    or (through == existing.transfers_through and baseline.net_transfers != existing.net_transfers)
                ):
                    raise SubmissionError("Daily baseline conflicts with recorded equity or transfer coverage")
            self._connection.execute(
                "INSERT INTO daily_baselines VALUES (?, ?, ?, ?, ?) ON CONFLICT(venue, day) "
                "DO UPDATE SET net_transfers=excluded.net_transfers, transfers_through=excluded.transfers_through",
                (
                    venue,
                    baseline.day.isoformat(),
                    str(baseline.opening_equity),
                    str(baseline.net_transfers),
                    through.isoformat(),
                ),
            )

    def daily_baseline(self, venue: str, day: date) -> DailyBaseline | None:
        self._require_daemon_venue(venue)
        row = self._connection.execute(
            "SELECT opening_equity, net_transfers, transfers_through FROM daily_baselines WHERE venue=? AND day=?",
            (venue, day.isoformat()),
        ).fetchone()
        if row is None:
            return None
        return DailyBaseline(
            self.network,
            self.account_address,
            day,
            Decimal(row[0]),
            Decimal(row[1]),
            datetime.fromisoformat(row[2]),
        )

    def record_default_venue_session(self, *, first_seen_at: datetime, equity: Decimal) -> None:
        """Atomically persist the first equity observation and its session-scope event."""
        venue = "hyperliquid"
        self._require_daemon_venue(venue)
        _aware(first_seen_at)
        if not equity.is_finite() or equity < 0:
            raise ValueError("Invalid first-seen equity")
        at = first_seen_at.astimezone(UTC)
        day = at.date().isoformat()
        with self._connection:
            self._connection.execute(
                "INSERT INTO daily_baselines VALUES (?, ?, ?, ?, ?)",
                (_DEFAULT_SESSION_KEY, day, str(equity), "0", at.isoformat()),
            )
            self._connection.execute(
                "INSERT INTO daemon_events (venue, occurred_at, kind, details_json) VALUES (?, ?, ?, ?)",
                (
                    venue,
                    at.isoformat(),
                    "session_baseline_established",
                    json.dumps({"day": day, "scope": "first_seen_session", "live_eligible": False}),
                ),
            )

    def append_daemon_event(self, venue: str, occurred_at: datetime, kind: str, details: dict[str, object]) -> int:
        self._require_daemon_venue(venue)
        _aware(occurred_at)
        if not kind.strip():
            raise ValueError("Expected a nonempty event kind")
        encoded = json.dumps(details, allow_nan=False)
        with self._connection:
            cursor = self._connection.execute(
                "INSERT INTO daemon_events (venue, occurred_at, kind, details_json) VALUES (?, ?, ?, ?)",
                (venue, occurred_at.astimezone(UTC).isoformat(), kind, encoded),
            )
            assert cursor.lastrowid is not None
            return cursor.lastrowid

    def daemon_events(self, venue: str, *, after_id: int = 0, limit: int = 100) -> tuple[DaemonEvent, ...]:
        """Read a page in append order, including events with matching timestamps."""
        self._require_daemon_venue(venue)
        if not 0 <= after_id <= 2**63 - 1 or not 1 <= limit <= 2**63 - 1:
            raise ValueError("Expected a nonnegative event cursor and a positive page size")
        return tuple(
            DaemonEvent(event_id, venue, datetime.fromisoformat(at), kind, json.loads(details))
            for event_id, at, kind, details in self._connection.execute(
                "SELECT id, occurred_at, kind, details_json FROM daemon_events "
                "WHERE venue=? AND id>? ORDER BY id LIMIT ?",
                (venue, after_id, limit),
            )
        )

    def assert_context(self, exchange: Exchange, account: Account, *, reduce_only: bool) -> None:
        if (exchange.network, exchange.account_address.lower()) != (self.network, self.account_address):
            raise SubmissionError("Exchange and journal network/account binding mismatch")
        if reduce_only:
            return
        latest = self._latest_halt_event()
        if latest is not None and latest[0] == "halt":
            raise SubmissionError("Order journal is halted; explicit release required before increasing exposure")
        if self.unresolved():
            raise SubmissionError("Unresolved intent: reconcile before increasing exposure")
        row = self._connection.execute("SELECT reconciled_at FROM binding WHERE id=1").fetchone()
        if row[0] is not None and account.observed_at <= datetime.fromisoformat(row[0]):
            raise SubmissionError("Refresh account snapshot after reconciliation")

    def record_intent(self, order: Order, now: datetime) -> None:
        _aware(now)
        request = json.dumps(
            {
                "coin": order.coin,
                "side": order.side,
                "quantity": str(order.quantity),
                "limit_price": str(order.limit_price),
                "reduce_only": order.reduce_only,
            }
        )
        try:
            with self._connection:
                self._connection.execute(
                    "INSERT INTO intents VALUES(?, ?, ?, ?, 'pending', NULL)",
                    (order.client_id.lower(), now.isoformat(), order.coin, request),
                )
        except sqlite3.IntegrityError:
            raise SubmissionError("Client order ID already exists") from None

    def mark(self, client_id: str, status: str, response: dict[str, object] | None = None) -> None:
        if status not in {"accepted", "unknown", "rejected", "reconciled"}:
            raise ValueError("status must be accepted, unknown, rejected or reconciled")
        encoded = json.dumps(response, separators=(",", ":")) if response is not None else None
        with self._connection:
            cursor = self._connection.execute(
                "UPDATE intents SET status=?, response_json=? WHERE client_id=?", (status, encoded, client_id.lower())
            )
            if cursor.rowcount != 1:
                raise SubmissionError("Unknown client order ID")

    def unresolved(self) -> tuple[str, ...]:
        return tuple(
            row[0]
            for row in self._connection.execute(
                "SELECT client_id FROM intents WHERE status IN ('pending','accepted','unknown') ORDER BY created_at"
            )
        )

    def record_expected_exposure(self, *, orders: tuple[Order, ...], positions: Mapping[str, Decimal]) -> None:
        """Checkpoint independently known default-venue exposure for the next adoption cycle."""
        encoded = _encode_exposure(orders, positions)
        with self._connection:
            cursor = self._connection.execute(
                "UPDATE default_venue_adoption SET expected_orders=?, expected_positions=? "
                "WHERE id=1 AND halt_reason IS NULL",
                encoded,
            )
            if cursor.rowcount != 1:
                raise SubmissionError("Cannot replace expected exposure while adoption is halted")

    def _adoption_halt(self) -> str | None:
        row = self._connection.execute("SELECT halt_reason FROM default_venue_adoption WHERE id=1").fetchone()
        if row is None:
            raise SubmissionError("Missing default-venue adoption state")
        return cast(str | None, row[0])

    def _compare_adoption_snapshot(self, snapshot: AccountSnapshot) -> VenueAdoption:
        """Compare a verified snapshot and latch discrepancies in one journal transaction."""
        actual_orders, actual_positions = _encode_exposure(snapshot.account.open_orders, snapshot.account.positions)
        with self._connection:
            row = self._connection.execute(
                "SELECT expected_orders, expected_positions, halt_reason FROM default_venue_adoption WHERE id=1"
            ).fetchone()
            if row is None:
                raise SubmissionError("Missing default-venue adoption state")
            expected_orders, expected_positions, halt_reason = row
            if halt_reason is not None:
                return VenueAdoption(None, halt_reason)
            differences = []
            if snapshot.has_unidentified_orders or actual_orders != expected_orders:
                differences.append("open orders")
            if actual_positions != expected_positions:
                differences.append("positions")
            if differences:
                reason = "Default venue differs from expected " + " and ".join(differences)
                self._connection.execute("UPDATE default_venue_adoption SET halt_reason=? WHERE id=1", (reason,))
                return VenueAdoption(None, reason)
        return VenueAdoption(snapshot)

    def intent_coin(self, client_id: str) -> str:
        row = self._connection.execute("SELECT coin FROM intents WHERE client_id=?", (client_id.lower(),)).fetchone()
        if row is None:
            raise SubmissionError("Unknown client order ID")
        return str(row[0])

    def assert_snapshot_after_reconciliation(self, snapshot: AccountSnapshot) -> None:
        row = self._connection.execute("SELECT reconciled_at FROM binding WHERE id=1").fetchone()
        if row[0] is not None:
            reconciled_at = datetime.fromisoformat(row[0])
            if snapshot.started_at <= reconciled_at or snapshot.clock.exchange_at <= reconciled_at:
                raise SubmissionError("Refresh account snapshot after reconciliation")

    def reconcile(self, info: OrderInfo, client_id: str, *, now: datetime) -> str:
        """Read official orderStatus by client ID. Missing orders remain unresolved."""
        _aware(now)
        endpoint = "https://api.hyperliquid.xyz" if self.network == "mainnet" else "https://api.hyperliquid-testnet.xyz"
        if info.base_url != endpoint:
            raise SubmissionError("Reconciliation endpoint does not match journal network")
        row = self._connection.execute(
            "SELECT request_json, created_at FROM intents WHERE client_id=?", (client_id.lower(),)
        ).fetchone()
        if row is None:
            raise SubmissionError("Unknown client order ID")
        if now < datetime.fromisoformat(row[1]):
            raise SubmissionError("Reconciliation timestamp precedes submission")
        try:
            response = info.query_order_by_cloid(self.account_address, Cloid.from_str(client_id.lower()))
        except Exception:
            raise SubmissionError("Could not query order status; intent remains unresolved") from None
        if response == {"status": "unknownOid"}:
            raise SubmissionError("Exchange does not know client ID; intent remains unresolved, do not resend")
        root = _object(response, "orderStatus response", {"status", "order"})
        if root["status"] != "order":
            raise SubmissionError("Malformed orderStatus response")
        envelope = _object(root["order"], "order status", {"order", "status", "statusTimestamp"})
        status = envelope["status"]
        allowed = {
            "open",
            "filled",
            "canceled",
            "rejected",
            "marginCanceled",
            "vaultWithdrawalCanceled",
            "openInterestCapCanceled",
            "selfTradeCanceled",
            "reduceOnlyCanceled",
            "siblingFilledCanceled",
            "delistedCanceled",
            "liquidatedCanceled",
            "scheduledCancel",
            "tickRejected",
            "minTradeNtlRejected",
            "perpMarginRejected",
            "reduceOnlyRejected",
            "badAloPxRejected",
            "iocCancelRejected",
            "badTriggerPxRejected",
            "marketOrderNoLiquidityRejected",
            "positionIncreaseAtOpenInterestCapRejected",
            "positionFlipAtOpenInterestCapRejected",
            "tooAggressiveAtOpenInterestCapRejected",
            "openInterestIncreaseRejected",
            "insufficientSpotBalanceRejected",
            "oracleRejected",
            "perpMaxPositionRejected",
        }
        if not isinstance(status, str) or status not in allowed:
            raise SubmissionError("Unsupported order status; intent remains unresolved")
        timestamp = envelope["statusTimestamp"]
        if type(timestamp) is not int or not 0 <= timestamp <= int(now.timestamp() * 1000):
            raise SubmissionError("Malformed order status timestamp")
        detail = envelope["order"]
        expected = cast(dict[str, object], json.loads(row[0]))
        if not isinstance(detail, dict):
            raise SubmissionError("Malformed reconciled order")
        required = {"coin", "side", "cloid", "reduceOnly", "limitPx", "origSz"}
        optional = {
            "sz",
            "oid",
            "timestamp",
            "triggerCondition",
            "isTrigger",
            "triggerPx",
            "children",
            "isPositionTpsl",
            "orderType",
            "tif",
        }
        if not required <= set(detail) or set(detail) - required - optional:
            raise SubmissionError("Malformed reconciled order fields")
        if (
            detail.get("cloid") != client_id.lower()
            or detail.get("coin") != expected["coin"]
            or detail.get("side") != ("B" if expected["side"] == "buy" else "A")
            or detail.get("reduceOnly") is not expected["reduce_only"]
        ):
            raise SubmissionError("Reconciled order does not match persisted intent")
        for name, saved in (("limitPx", "limit_price"), ("origSz", "quantity")):
            _positive_text(detail.get(name), name)
            if Decimal(detail[name]) != Decimal(str(expected[saved])):
                raise SubmissionError("Reconciled order does not match persisted intent")
        with self._connection:
            self._connection.execute(
                "UPDATE intents SET status='reconciled', response_json=? WHERE client_id=?",
                (json.dumps(root), client_id.lower()),
            )
            completed_at = max(now, datetime.now(UTC))
            self._connection.execute("UPDATE binding SET reconciled_at=? WHERE id=1", (completed_at.isoformat(),))
        return status

    def close(self) -> None:
        self._connection.close()
        self._lock.close()


def new_client_id() -> str:
    return f"0x{uuid.uuid4().hex}"


def reconcile_restart(
    info: OrderInfo, journal: OrderJournal, *, baseline: Callable[[datetime], DailyBaseline]
) -> AccountSnapshot:
    """Reconcile every unresolved intent before acquiring fresh exchange account state."""
    for client_id in journal.unresolved():
        journal.reconcile(info, client_id, now=datetime.now(UTC))
    snapshot = load_account_snapshot(
        network=journal.network, account_address=journal.account_address, baseline=baseline
    )
    journal.assert_snapshot_after_reconciliation(snapshot)
    return snapshot


def adopt_default_venue(
    info: OrderInfo, journal: OrderJournal, *, baseline: Callable[[datetime], DailyBaseline]
) -> VenueAdoption:
    """Run one read-only adoption cycle. Only a fresh match grants readiness."""
    halt_reason = journal._adoption_halt()
    if halt_reason is not None:
        return VenueAdoption(None, halt_reason)
    snapshot = reconcile_restart(info, journal, baseline=baseline)
    snapshot.check(network=journal.network, address=journal.account_address, now=datetime.now(UTC), maximum_age=5)
    return journal._compare_adoption_snapshot(snapshot)


def cancel_order(exchange: Exchange, journal: OrderJournal, client_id: str, *, live: bool) -> None:
    """Cancel a persisted native order; even confirmation requires subsequent reconciliation."""
    if live is not True:
        raise SubmissionError("Cancellation requires an explicit live mode")
    if (exchange.network, exchange.account_address.lower()) != (journal.network, journal.account_address):
        raise SubmissionError("Exchange and journal network/account binding mismatch")
    coin = journal.intent_coin(client_id)
    cloid = Cloid.from_str(client_id.lower())
    # A lost cancellation response is ambiguous just like a lost submission response.
    journal.mark(client_id, "unknown")
    try:
        response = exchange.cancel_by_cloid(coin, cloid)
    except Exception:
        raise SubmissionError("Cancellation outcome unknown; reconcile before increasing exposure") from None
    root = _object(response, "cancel response", {"status", "response"})
    if root["status"] != "ok":
        raise SubmissionError("Cancellation not confirmed; reconcile before increasing exposure")
    envelope = _object(root["response"], "cancel envelope", {"type", "data"})
    data = _object(envelope["data"], "cancel data", {"statuses"})
    if envelope["type"] != "cancel" or data["statuses"] != ["success"]:
        raise SubmissionError("Cancellation not confirmed; reconcile before increasing exposure")


def arm_cancel_deadline(exchange: Exchange, *, now: datetime, after: timedelta) -> None:
    _aware(now)
    if not timedelta(seconds=5) <= after <= timedelta(minutes=5):
        raise ValueError("Cancellation deadline must be at least 5 seconds and at most 5 minutes ahead")
    try:
        response = exchange.schedule_cancel(int((now + after).timestamp() * 1000))
    except Exception:
        raise SubmissionError("Cancellation deadline outcome unknown; no order sent") from None
    root = _object(response, "scheduleCancel response", {"status", "response"})
    if root != {"status": "ok", "response": {"type": "default"}}:
        raise SubmissionError("Hyperliquid did not confirm the cancellation deadline")


def submit_limit_order(
    exchange: Exchange,
    journal: OrderJournal,
    order: Order,
    *,
    now: datetime,
    live: bool,
    risk: RiskContext,
    time_in_force: TimeInForce = "Ioc",
) -> Submission:
    """IOC by default. Accepted and uncertain orders both require subsequent reconciliation."""
    if live is not True:
        raise SubmissionError("Live submission requires an explicit live mode")
    _aware(now)
    if time_in_force not in ("Ioc", "Gtc"):
        raise ValueError("time_in_force must be Ioc or Gtc")
    check_order(order, risk.instrument, risk.quote, risk.account, risk.limits, now=now)
    if risk.snapshot is None or risk.snapshot.account is not risk.account:
        raise SubmissionError("Submission requires an authoritative account snapshot matching risk account")
    if risk.snapshot.venue is not Venue.DEFAULT:
        raise SubmissionError("Submission requires a native account snapshot")
    try:
        risk.snapshot.check(
            network=journal.network,
            address=journal.account_address,
            now=now,
            maximum_age=risk.limits.max_account_age_seconds,
        )
    except AccountSnapshotError as error:
        raise SubmissionError(str(error)) from None
    journal.assert_context(exchange, risk.account, reduce_only=order.reduce_only)
    if not order.reduce_only:
        journal.assert_snapshot_after_reconciliation(risk.snapshot)
    cloid = Cloid.from_str(order.client_id.lower())
    size = _sdk_decimal(order.quantity, "quantity")
    price = _sdk_decimal(order.limit_price, "limit_price")
    order_type: OrderType = {"limit": {"tif": time_in_force}}
    request: OrderRequest = {
        "coin": order.coin,
        "is_buy": order.side == "buy",
        "sz": size,
        "limit_px": price,
        "order_type": order_type,
        "reduce_only": order.reduce_only,
        "cloid": cloid,
    }
    try:
        order_request_to_order_wire(request, 0)
    except (ValueError, TypeError, AttributeError):
        raise SubmissionError("SDK order serialization failed; no order sent") from None
    if time_in_force == "Gtc":
        cancel_at = now + timedelta(seconds=30)
        arm_cancel_deadline(exchange, now=now, after=timedelta(seconds=30))
        now = datetime.now(UTC)
        if cancel_at - now < timedelta(seconds=5):
            raise SubmissionError("Cancellation deadline must remain at least 5 seconds ahead; no order sent")
        try:
            risk.snapshot.check(
                network=journal.network,
                address=journal.account_address,
                now=now,
                maximum_age=risk.limits.max_account_age_seconds,
            )
        except AccountSnapshotError as error:
            raise SubmissionError(str(error)) from None
        check_order(order, risk.instrument, risk.quote, risk.account, risk.limits, now=now)
        journal.assert_context(exchange, risk.account, reduce_only=order.reduce_only)
        if not order.reduce_only:
            journal.assert_snapshot_after_reconciliation(risk.snapshot)
    journal.record_intent(order, now.astimezone(UTC))
    try:
        response = exchange.order(order.coin, order.side == "buy", size, price, order_type, order.reduce_only, cloid)
    except Exception:
        journal.mark(order.client_id, "unknown")
        raise SubmissionError(f"Submission outcome unknown for {order.client_id}; reconcile before retrying") from None
    try:
        outcome, root = _order_response(response, order)
        if outcome == "resting" and time_in_force == "Ioc":
            raise SubmissionError("Unexpected resting result for IOC; reconcile exchange state")
    except OrderRejected:
        journal.mark(order.client_id, "rejected")
        raise
    except SubmissionError:
        journal.mark(order.client_id, "unknown")
        raise
    journal.mark(order.client_id, "accepted", root)
    return Submission(order.client_id, now, root, outcome)
