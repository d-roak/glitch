"""Explicit, single-order Polymarket boundary; no runner or implicit approvals."""

from __future__ import annotations

import fcntl
import json
import logging
import os
import re
import sqlite3
import time
from collections.abc import Callable
from dataclasses import dataclass, replace
from decimal import ROUND_CEILING, Decimal
from importlib.metadata import version
from pathlib import Path
from typing import Literal, Self
from urllib.error import HTTPError, URLError
from urllib.request import urlopen

from polymarket import ApiKeyCreds, PolymarketError, SecureClient
from polymarket._internal.protocol import is_v2_position_id
from polymarket.models.clob.order_response import AcceptedOrder, RejectedOrder
from polymarket.models.clob.orders import SignedOrder

from quant.polymarket import Book, Level, Market, validate_book

COLLATERAL_SCALE = Decimal(1_000_000)
EXCHANGE = "0xe111180000d2663c0091e4f400237545b87b996b"
GEO_URL = "https://polymarket.com/api/geoblock"


def _now_ms() -> int:
    return time.time_ns() // 1_000_000


def _decimal(value: Decimal, name: str, *, zero: bool = False) -> Decimal:
    if not isinstance(value, Decimal) or not value.is_finite() or value < 0 or (not zero and value == 0):
        raise ExecutionError(f"{name} must be a finite {'nonnegative' if zero else 'positive'} Decimal")
    return value


class ExecutionError(RuntimeError):
    """Fail-closed execution precondition or uncertain exchange outcome."""


@dataclass(frozen=True)
class Order:
    client_id: str
    outcome: str
    side: str
    shares: Decimal
    limit_price: Decimal


@dataclass(frozen=True)
class Limits:
    max_order_cash: Decimal
    max_total_position_shares: Decimal
    max_fee_rate: Decimal
    max_age_ms: int = 2000
    minimum_remaining_ms: int = 30_000


@dataclass(frozen=True)
class VerifiedMarket:
    market: Market
    verified_at_ms: int
    accepting_orders: bool


@dataclass(frozen=True)
class Snapshot:
    market: Market
    book: Book
    collateral: Decimal
    collateral_allowance: Decimal
    inventory: Decimal
    inventory_allowance: Decimal
    total_position_shares: Decimal
    sampled_at_ms: int


def prepare_order(market: Market, book: Book, order: Order, limits: Limits, *, now_ms: int) -> dict[str, object]:
    """Paper by default. This validates a bounded quote, never predicts a fill."""
    if order.side not in ("BUY", "SELL") or order.outcome not in ("up", "down"):
        raise ExecutionError("Expected BUY/SELL and up/down")
    if re.fullmatch(r"[a-zA-Z0-9_-]{1,64}", order.client_id) is None:
        raise ExecutionError("Expected a bounded client ID")
    for name, value in (
        ("shares", order.shares),
        ("limit_price", order.limit_price),
        ("max_order_cash", limits.max_order_cash),
        ("max_total_position_shares", limits.max_total_position_shares),
        ("max_fee_rate", limits.max_fee_rate),
    ):
        _decimal(value, name)
    if type(limits.max_age_ms) is not int or not 1 <= limits.max_age_ms <= 2000:
        raise ExecutionError("max_age_ms must be in [1,2000]")
    if type(limits.minimum_remaining_ms) is not int or limits.minimum_remaining_ms < 30_000:
        raise ExecutionError("At least 30 seconds must remain before expiry")
    if type(now_ms) is not int or not market.start_ms <= now_ms < market.end_ms - limits.minimum_remaining_ms:
        raise ExecutionError("Market is not inside the permitted execution window")
    if market.fee_rate > limits.max_fee_rate:
        raise ExecutionError("Current market fee exceeds the approved fee ceiling")
    if book.condition_id != market.condition_id or book.token_id != market.token_for(order.outcome):
        raise ExecutionError("Book token and condition must match the requested market outcome")
    try:
        validate_book(market, book, now_ms=now_ms, max_age_ms=limits.max_age_ms)
    except ValueError:
        raise ExecutionError("Book constraints or freshness are invalid") from None
    if any(
        type(stamp) is not int or not 0 <= now_ms - stamp <= limits.max_age_ms
        for stamp in (book.source_ms, book.received_ms)
    ):
        raise ExecutionError("Book is stale or future dated")
    if (
        order.limit_price >= 1
        or order.limit_price % market.tick_size
        or order.shares < market.min_shares
        or order.shares % Decimal("0.01")
    ):
        raise ExecutionError("Price tick, share precision, or minimum size is invalid")
    if (
        not book.bids
        or not book.asks
        or max(level.price for level in book.bids) >= min(level.price for level in book.asks)
    ):
        raise ExecutionError("Expected a nonempty uncrossed book")
    levels = book.asks if order.side == "BUY" else book.bids
    available = Decimal(0)
    for level in levels:
        _decimal(level.price, "book price")
        _decimal(level.size, "book size")
        if (order.side == "BUY" and level.price <= order.limit_price) or (
            order.side == "SELL" and level.price >= order.limit_price
        ):
            available += level.size
    if available < order.shares:
        raise ExecutionError("Insufficient displayed liquidity inside the FOK limit")
    notional = order.shares * order.limit_price
    if notional * COLLATERAL_SCALE != (notional * COLLATERAL_SCALE).to_integral_value():
        raise ExecutionError("Signed cash amount must be exact in six-decimal collateral units")
    # Fee curve peaks at 0.5; reserve the maximum even if the execution price improves.
    fee_reserve = (order.shares * limits.max_fee_rate * Decimal("0.25") ** market.fee_exponent).quantize(
        Decimal("0.00001"), rounding=ROUND_CEILING
    )
    # Settlement may fragment across makers. Without verified fee rounding rules,
    # reserve one fee-rounding quantum per atomic share unit, not per displayed
    # level. Deliberately expensive; do not pretend this is a live-ready estimate.
    fee_reserve += order.shares * COLLATERAL_SCALE * Decimal("0.00001")
    cash_reserve = notional + fee_reserve if order.side == "BUY" else Decimal(0)
    if notional + fee_reserve > limits.max_order_cash:
        raise ExecutionError("Order exceeds the per-order cash-risk cap")
    return {
        "client_id": order.client_id,
        "condition_id": market.condition_id,
        "token_id": book.token_id,
        "outcome": order.outcome,
        "side": order.side,
        "shares": str(order.shares),
        "limit_price": str(order.limit_price),
        "cash_reserve": str(cash_reserve),
        "fee_reserve": str(fee_reserve),
        "order_type": "FOK",
        "live_eligible": False,
    }


def check_geoblock() -> None:
    """Eligibility errors, including HTTP 451, fail closed; no retries or bypass."""

    def unique_object(pairs: list[tuple[str, object]]) -> dict[str, object]:
        result: dict[str, object] = {}
        for key, value in pairs:
            if key in result:
                raise ValueError("Duplicate eligibility field")
            result[key] = value
        return result

    try:
        with urlopen(GEO_URL, timeout=10) as response:
            raw = response.read(4097)
        if len(raw) > 4096:
            raise ExecutionError("Geographic eligibility response is oversized")
        data = json.loads(raw, object_pairs_hook=unique_object)
    except (HTTPError, URLError, OSError, ValueError):
        raise ExecutionError("Geographic eligibility unavailable; live execution disabled") from None
    if (
        not isinstance(data, dict)
        or set(data) != {"blocked", "ip", "country", "region"}
        or data["blocked"] is not False
    ):
        raise ExecutionError("Geographic eligibility is blocked or unverifiable")
    if not isinstance(data["country"], str) or re.fullmatch(r"[A-Z]{2}", data["country"]) is None:
        raise ExecutionError("Geographic eligibility country is invalid")
    if any(not isinstance(data[key], str) or len(data[key]) > 256 for key in ("ip", "region")):
        raise ExecutionError("Geographic eligibility metadata is invalid")


@dataclass(repr=False)
class LiveSession:
    sdk: SecureClient
    verify_market: Callable[[SecureClient, Market], VerifiedMarket]
    wallet: str
    wallet_type: str

    def snapshot(self, expected: Market, outcome: str) -> Snapshot:
        started = _now_ms()
        verified = self.verify_market(self.sdk, expected)
        if (
            verified.market != expected
            or verified.accepting_orders is not True
            or not started <= verified.verified_at_ms <= _now_ms()
        ):
            raise ExecutionError("Fresh exchange market/rule/strike verification failed")
        token = expected.token_for(outcome)
        if is_v2_position_id(token):
            raise ExecutionError("Protocol-v2 position IDs require a separately verified exchange domain")
        if self.sdk.wallet.lower() != self.wallet or self.sdk.wallet_type != self.wallet_type:
            raise ExecutionError("SDK account identity differs from the configured wallet")
        page = self.sdk.list_open_orders().first_page()
        if page.items or page.has_more:
            raise ExecutionError("Existing exchange open orders must be reconciled first")
        book = self.sdk.get_order_book(token_id=token)
        if (
            book.neg_risk
            or book.timestamp is None
            or str(book.condition_id) != expected.condition_id
            or str(book.token_id) != token
            or book.tick_size != expected.tick_size
            or book.min_order_size != expected.min_shares
        ):
            raise ExecutionError("Exchange book identity, domain, or trading constraints changed")
        cash = self.sdk.get_balance_allowance(asset_type="COLLATERAL")
        inventory = self.sdk.get_balance_allowance(asset_type="CONDITIONAL", token_id=token)
        total = Decimal(0)
        selected = Decimal(0)
        seen: set[str] = set()
        for count, position in enumerate(
            self.sdk.list_positions(user=self.wallet, full_history=True).iter_items(), start=1
        ):
            if count > 1000 or position.wallet.lower() != self.wallet:
                raise ExecutionError("Account positions exceed bounds or have a wrong owner")
            if position.asset_id in seen:
                raise ExecutionError("Duplicate account position identity")
            seen.add(position.asset_id)
            size = _decimal(position.current_size, "position shares", zero=True)
            total += size
            if position.asset_id == token:
                selected = size
        return Snapshot(
            expected,
            Book(
                str(book.condition_id),
                str(book.token_id),
                int(book.timestamp.timestamp() * 1000),
                _now_ms(),
                tuple(
                    Level(item.price, item.size)
                    for item in sorted(book.bids, key=lambda item: item.price, reverse=True)
                ),
                tuple(Level(item.price, item.size) for item in sorted(book.asks, key=lambda item: item.price)),
            ),
            Decimal(cash.balance) / COLLATERAL_SCALE,
            Decimal(next((value for key, value in cash.allowances.items() if key.lower() == EXCHANGE), 0))
            / COLLATERAL_SCALE,
            Decimal(inventory.balance) / COLLATERAL_SCALE,
            Decimal(next((value for key, value in inventory.allowances.items() if key.lower() == EXCHANGE), 0))
            / COLLATERAL_SCALE,
            total - selected + max(selected, Decimal(inventory.balance) / COLLATERAL_SCALE),
            started,
        )


def create_live_session(
    *,
    live: bool = False,
    wallet_type: str | None = None,
    verify_market: Callable[[SecureClient, Market], VerifiedMarket] | None = None,
) -> LiveSession:
    """No default live verifier exists: exact oracle/strike provenance remains unverified.

    Caller must supply an independently reviewed, fresh public-market verifier.
    This constructor never derives API keys, deploys wallets, or changes allowances.
    """
    if live is not True or verify_market is None:
        raise ExecutionError("Explicit live authorization and a verified fresh market reader are required")
    if wallet_type != "EOA":
        raise ExecutionError("Only an explicitly configured EOA wallet is reviewed")
    check_geoblock()
    if version("polymarket-client") != "0.10.0":
        raise ExecutionError("Only the reviewed polymarket-client 0.10.0 is supported")
    for name in ("polymarket", "httpx", "httpcore", "hpack"):
        logging.getLogger(name).setLevel(logging.CRITICAL)
    try:
        wallet = os.environ["POLYMARKET_WALLET_ADDRESS"]
        if re.fullmatch(r"0x[0-9a-fA-F]{40}", wallet) is None:
            raise ExecutionError("Expected the configured public wallet address")
        credentials = ApiKeyCreds(
            key=os.environ["POLYMARKET_API_KEY"],
            secret=os.environ["POLYMARKET_API_SECRET"],
            passphrase=os.environ["POLYMARKET_API_PASSPHRASE"],
        )
        if not all((credentials.key, credentials.secret, credentials.passphrase)):
            raise ExecutionError("Explicit existing API credentials must be nonempty")
        # Public create() can replace invalid credentials and deploy a wallet.
        # Pinned _create skips both only with explicit wallet/creds and validate=False.
        sdk = SecureClient._create(
            private_key=os.environ["POLYMARKET_PRIVATE_KEY"],
            wallet=wallet,
            credentials=credentials,
            validate_credentials=False,
        )
    except (KeyError, ValueError, PolymarketError):
        raise ExecutionError("Required Polymarket credentials are missing or invalid") from None
    if sdk.wallet.lower() != wallet.lower() or sdk.wallet_type != wallet_type:
        sdk.close()
        raise ExecutionError("Configured wallet identity/type could not be verified")
    try:
        if credentials.key not in sdk.fetch_api_keys():
            raise ExecutionError("Configured API credentials are not active")
    except Exception:
        sdk.close()
        raise ExecutionError("Existing API credential validation failed; no credentials were created") from None
    return LiveSession(sdk, verify_market, wallet.lower(), wallet_type)


class Journal:
    """Use one canonical path per dedicated wallet across all runners.

    Locks are filesystem-local, not distributed. Accepted/unknown intents stay
    locked: this module deliberately has no terminal settlement/clearing API.
    """

    def __init__(self, path: Path, wallet: str) -> None:
        if re.fullmatch(r"0x[0-9a-fA-F]{40}", wallet) is None:
            raise ExecutionError("Expected an explicit public wallet address")
        if any(item.is_symlink() for item in (path, *path.parents)):
            raise ExecutionError("Journal paths must not contain symlinks")
        path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
        self.path = path
        self.wallet = wallet.lower()
        self._lock = os.open(path.with_suffix(".lock"), os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
        try:
            fcntl.flock(self._lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            os.close(self._lock)
            raise ExecutionError("Another process owns this account journal") from None
        try:
            descriptor = os.open(path, os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
            os.fchmod(descriptor, 0o600)
            os.close(descriptor)
            os.fchmod(self._lock, 0o600)
            self._db = sqlite3.connect(path)
            self._db.execute("PRAGMA synchronous=FULL")
            self._db.execute("CREATE TABLE IF NOT EXISTS account(wallet TEXT PRIMARY KEY)")
            self._db.execute(
                "CREATE TABLE IF NOT EXISTS orders(client_id TEXT PRIMARY KEY, intent TEXT NOT NULL, "
                "status TEXT NOT NULL, order_id TEXT, created_ms INTEGER NOT NULL)"
            )
            existing = self._db.execute("SELECT wallet FROM account").fetchall()
            if existing and existing != [(self.wallet,)]:
                raise ExecutionError("Journal is bound to a different wallet")
            self._db.execute("INSERT OR IGNORE INTO account(wallet) VALUES (?)", (self.wallet,))
            self._db.commit()
        except Exception:
            if hasattr(self, "_db"):
                self._db.close()
            os.close(self._lock)
            raise

    def __enter__(self) -> Self:
        return self

    def __exit__(self, *args: object) -> None:
        self.close()

    def close(self) -> None:
        self._db.close()
        os.close(self._lock)

    def begin(self, client_id: str, intent: dict[str, object], now_ms: int) -> None:
        if re.fullmatch(r"[a-zA-Z0-9_-]{1,64}", client_id) is None:
            raise ExecutionError("Expected a bounded client ID")
        if self._db.execute("SELECT 1 FROM orders WHERE client_id=?", (client_id,)).fetchone():
            raise ExecutionError("Duplicate client ID; orders are never automatically resent")
        if self._db.execute("SELECT 1 FROM orders WHERE status != 'rejected'").fetchone():
            raise ExecutionError("An unresolved intent locks this account journal")
        self._db.execute(
            "INSERT INTO orders VALUES (?,?,?,NULL,?)",
            (client_id, json.dumps(intent, sort_keys=True, allow_nan=False), "prepared", now_ms),
        )
        self._db.commit()

    def _mark_submitting(self, client_id: str) -> None:
        self._transition(client_id, "prepared", "submitting")

    def _record_submission(self, client_id: str, status: str, order_id: str | None = None) -> None:
        if status not in {"unknown", "accepted", "rejected"}:
            raise ExecutionError("Unknown journal transition")
        previous = "prepared" if status == "rejected" else "submitting"
        self._transition(client_id, previous, status, order_id)

    def _transition(self, client_id: str, previous: str, status: str, order_id: str | None = None) -> None:
        with self._db:
            result = self._db.execute(
                "UPDATE orders SET status=?, order_id=? WHERE client_id=? AND status=?",
                (status, order_id, client_id, previous),
            )
            if result.rowcount != 1:
                raise ExecutionError("Unknown journal transition")

    def get(self, client_id: str) -> tuple[str, str | None, dict[str, object]]:
        row = self._db.execute("SELECT status,order_id,intent FROM orders WHERE client_id=?", (client_id,)).fetchone()
        if row is None:
            raise ExecutionError("Unknown client ID")
        return str(row[0]), row[1], json.loads(str(row[2]))


def _signed_fok(session: LiveSession, order: Order, token: str) -> SignedOrder:
    side: Literal["BUY", "SELL"] = "BUY" if order.side == "BUY" else "SELL"
    signed = session.sdk.create_limit_order(token_id=token, price=order.limit_price, size=order.shares, side=side)
    shares = int(order.shares * COLLATERAL_SCALE)
    cash = int(order.shares * order.limit_price * COLLATERAL_SCALE)
    if (
        signed.token_id != token
        or signed.side != order.side
        or signed.maker.lower() != session.wallet
        or signed.signer.lower() != session.sdk.signer.lower()
        or signed.maker_amount != (cash if side == "BUY" else shares)
        or signed.taker_amount != (shares if side == "BUY" else cash)
        or signed.expiration != 0
        or signed.post_only
        or signed.builder != "0x" + "0" * 64
        or signed.signature_type
        != {"EOA": 0, "POLY_PROXY": 1, "GNOSIS_SAFE": 2, "DEPOSIT_WALLET": 3}[session.wallet_type]
    ):
        raise ExecutionError("SDK signed order differs from the approved exact-share intent")
    # The pinned SDK signs order amounts, not transport order_type. Never use
    # convenience place_* methods: those may approve allowances and resubmit.
    return replace(signed, order_type="FOK")


def submit_single_order(
    market: Market,
    book: Book,
    order: Order,
    limits: Limits,
    *,
    live: bool = False,
    session: LiveSession | None = None,
    journal: Journal | None = None,
) -> dict[str, object]:
    """One explicit FOK request, never a retry. Accepted is not settled.

    Live use needs an externally audited fresh oracle/rule verifier. It has not
    been verified in this environment, whose eligibility endpoint returned 451.
    """
    plan = prepare_order(market, book, order, limits, now_ms=_now_ms())
    if live is False:
        return plan
    if live is not True or session is None or journal is None or journal.wallet != session.wallet:
        raise ExecutionError("Live submission requires an explicit session and its account-bound journal")
    check_geoblock()
    try:
        state = session.snapshot(market, order.outcome)
        now = _now_ms()
        if state.market != market or not 0 <= now - state.sampled_at_ms <= limits.max_age_ms:
            raise ExecutionError("Account or market snapshot is stale or mismatched")
        plan = prepare_order(market, state.book, order, limits, now_ms=now)
        for name in ("collateral", "collateral_allowance", "inventory", "inventory_allowance", "total_position_shares"):
            _decimal(getattr(state, name), name, zero=True)
        reserve = Decimal(str(plan["cash_reserve"]))
        exposure = max(state.total_position_shares, state.inventory)
        projected_exposure = exposure + (order.shares if order.side == "BUY" else -order.shares)
        if projected_exposure > limits.max_total_position_shares:
            raise ExecutionError("Account position exposure exceeds the approved cap")
        if order.side == "BUY" and min(state.collateral, state.collateral_allowance) < reserve:
            raise ExecutionError("Insufficient approved collateral including the fee reserve")
        if order.side == "SELL" and min(state.inventory, state.inventory_allowance) < order.shares:
            raise ExecutionError("Insufficient owned and approved outcome inventory; naked sells are prohibited")
    except Exception:
        raise ExecutionError("Live account, inventory, collateral, or market preflight failed") from None
    journal.begin(order.client_id, plan, now)
    try:
        signed = _signed_fok(session, order, state.book.token_id)
        now = _now_ms()
        prepare_order(market, state.book, order, limits, now_ms=now)
        if not 0 <= now - state.sampled_at_ms <= limits.max_age_ms:
            raise ExecutionError("Account snapshot expired while signing")
    except Exception:
        journal._record_submission(order.client_id, "rejected")
        raise ExecutionError("Signing validation failed before submission; no request sent") from None
    try:
        journal._mark_submitting(order.client_id)
    except sqlite3.Error:
        raise ExecutionError("Submission checkpoint failed; no request sent; do not resend") from None
    now = _now_ms()
    if not 0 <= now - state.sampled_at_ms <= limits.max_age_ms:
        raise ExecutionError("Account snapshot expired at the submission checkpoint; journal remains locked")
    prepare_order(market, state.book, order, limits, now_ms=now)
    try:
        result = session.sdk.post_order(signed)
    except Exception:
        journal._record_submission(order.client_id, "unknown")
        raise ExecutionError("Submission outcome is unknown; journal remains locked; do not resend") from None
    if isinstance(result, AcceptedOrder) and re.fullmatch(r"0x[0-9a-fA-F]{64}", result.order_id):
        journal._record_submission(order.client_id, "accepted", result.order_id)
        return {
            **plan,
            "status": "accepted",
            "exchange_status": result.status,
            "order_id": result.order_id,
            "settled": False,
        }
    if isinstance(result, RejectedOrder):
        journal._record_submission(order.client_id, "unknown")
        # SDK normalization can discard an order ID from contradictory responses.
        return {**plan, "status": "unknown", "exchange_status": "rejected", "settled": False}
    journal._record_submission(order.client_id, "unknown")
    raise ExecutionError("Submission response is unknown; journal remains locked; do not resend")
