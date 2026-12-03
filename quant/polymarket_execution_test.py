from __future__ import annotations

import io
import logging
import sqlite3
from dataclasses import replace
from datetime import UTC, datetime
from decimal import Decimal
from email.message import Message
from pathlib import Path
from types import SimpleNamespace
from typing import Literal, cast
from urllib.error import HTTPError

import httpx
import pytest
from eth_account import Account
from polymarket import SecureClient
from polymarket._internal.actions.orders.post import build_post_order_request
from polymarket.models.clob.order_response import AcceptedOrder
from polymarket.models.clob.orders import SignedOrder
from polymarket.models.types import TokenId
from polymarket.types import EvmAddress, HexString

from quant.polymarket import Book, Level, Market
from quant.polymarket_execution import (
    ExecutionError,
    Journal,
    Limits,
    LiveSession,
    Order,
    Snapshot,
    VerifiedMarket,
    check_geoblock,
    create_live_session,
    prepare_order,
    submit_single_order,
)

WALLET = "0x" + "1" * 40
TOKEN = str((1 << 128) + (1 << 64) + 1)
NOW = 1_900_000


def market() -> Market:
    return Market(
        "BTC",
        "0x" + "a" * 64,
        TOKEN,
        str(int(TOKEN) + 1),
        1_800_000,
        2_100_000,
        Decimal("100"),
        "chainlink_twap60",
        60,
        "b" * 64,
        Decimal("0.01"),
        Decimal("5"),
        Decimal("0.07"),
        1,
        True,
    )


def book() -> Book:
    return Book(
        market().condition_id,
        TOKEN,
        NOW,
        NOW,
        (Level(Decimal("0.49"), Decimal("100")),),
        (Level(Decimal("0.50"), Decimal("100")),),
    )


def order() -> Order:
    return Order("first", "up", "BUY", Decimal("10"), Decimal("0.50"))


def limits() -> Limits:
    return Limits(Decimal("200"), Decimal("100"), Decimal("0.07"))


def snapshot() -> Snapshot:
    return Snapshot(
        market(), book(), Decimal("1000"), Decimal("1000"), Decimal("10"), Decimal("100"), Decimal("10"), NOW
    )


class FakeSDK:
    wallet = WALLET
    wallet_type = "EOA"
    signer = WALLET

    def __init__(self) -> None:
        self.post_calls = 0
        self.signed: SignedOrder | None = None
        self.fail = False

    def create_limit_order(self, **kwargs: object) -> SignedOrder:
        side = cast(str, kwargs["side"])
        shares = cast(Decimal, kwargs["size"])
        price = cast(Decimal, kwargs["price"])
        return SignedOrder(
            builder=HexString("0x" + "0" * 64),
            expiration=0,
            maker=EvmAddress(WALLET),
            maker_amount=int((shares * price if side == "BUY" else shares) * 1_000_000),
            metadata=HexString("0x" + "0" * 64),
            order_type="GTC",
            salt=1,
            side=cast(Literal["BUY", "SELL"], side),
            signature=HexString("0x" + "1" * 130),
            signature_type=0,
            signer=EvmAddress(WALLET),
            taker_amount=int((shares if side == "BUY" else shares * price) * 1_000_000),
            timestamp=NOW,
            token_id=TokenId(TOKEN),
        )

    def post_order(self, signed: SignedOrder) -> AcceptedOrder:
        self.post_calls += 1
        self.signed = signed
        if self.fail:
            raise TimeoutError("untrusted SDK detail containing secret")
        return AcceptedOrder.model_validate(
            {
                "ok": True,
                "order_id": "0x" + "c" * 64,
                "status": "matched",
                "making_amount": "5",
                "taking_amount": "10",
                "trade_ids": ["trade"],
                "transactions_hashes": [],
            }
        )


def test_journal_rejects_nonaddress_wallet(tmp_path: Path) -> None:
    with pytest.raises(ExecutionError, match="wallet"):
        Journal(tmp_path / "orders.sqlite", "unknown")


def test_journal_locks_concurrent_process_and_binds_wallet(tmp_path: Path) -> None:
    path = tmp_path / "orders.sqlite"
    with Journal(path, WALLET):
        with pytest.raises(ExecutionError, match="Another process"):
            Journal(path, WALLET)
    with pytest.raises(ExecutionError, match="different wallet"):
        Journal(path, "0x" + "2" * 40)


def test_journal_persists_intent_and_blocks_unknown_restarts(tmp_path: Path) -> None:
    path = tmp_path / "orders.sqlite"
    with Journal(path, WALLET) as journal:
        journal.begin("first", {"shares": "10"}, NOW)
    with sqlite3.connect(path) as connection:
        connection.execute("UPDATE orders SET status = 'intent'")
    with Journal(path, WALLET) as journal:
        with pytest.raises(ExecutionError, match="unresolved"):
            journal.begin("second", {}, NOW)
        with pytest.raises(ExecutionError, match="Duplicate"):
            journal.begin("first", {}, NOW)


def test_factory_missing_verifier_never_reads_secrets(monkeypatch: pytest.MonkeyPatch) -> None:
    class ForbiddenEnvironment(dict[str, str]):
        def __getitem__(self, key: str) -> str:
            raise AssertionError("Secrets must not be read")

    monkeypatch.setattr("quant.polymarket_execution.os.environ", ForbiddenEnvironment())
    with pytest.raises(ExecutionError, match="market reader"):
        create_live_session(live=True, wallet_type="EOA")


def test_factory_blocked_geo_never_reads_secrets(monkeypatch: pytest.MonkeyPatch) -> None:
    def blocked() -> None:
        raise ExecutionError("blocked")

    monkeypatch.setattr("quant.polymarket_execution.check_geoblock", blocked)
    monkeypatch.setattr("quant.polymarket_execution.os.environ", {})
    with pytest.raises(ExecutionError, match="blocked"):
        create_live_session(
            live=True, wallet_type="EOA", verify_market=lambda sdk, expected: (_ for _ in ()).throw(AssertionError())
        )


def test_paper_reserves_cash_plus_worst_price_fee() -> None:
    plan = prepare_order(market(), book(), order(), limits(), now_ms=NOW)
    assert (plan["cash_reserve"], plan["fee_reserve"], plan["live_eligible"]) == ("105.17500", "100.17500", False)


@pytest.mark.parametrize(
    "bad",
    [
        replace(order(), shares=Decimal("4")),
        replace(order(), shares=Decimal("5.001")),
        replace(order(), limit_price=Decimal("0.501")),
        replace(order(), outcome="yes"),
        replace(order(), side="sell"),
        replace(order(), shares=cast(Decimal, 10.0)),
    ],
)
def test_rejects_invalid_financial_inputs(bad: Order) -> None:
    with pytest.raises(ExecutionError):
        prepare_order(market(), book(), bad, limits(), now_ms=NOW)


def live_session(monkeypatch: pytest.MonkeyPatch, sdk: FakeSDK, state: Snapshot | None = None) -> LiveSession:
    monkeypatch.setattr("quant.polymarket_execution.check_geoblock", lambda: None)
    monkeypatch.setattr("quant.polymarket_execution._now_ms", lambda: NOW)
    monkeypatch.setattr(LiveSession, "snapshot", lambda self, market, outcome: state or snapshot())
    return LiveSession(
        cast(SecureClient, sdk), lambda sdk, expected: (_ for _ in ()).throw(AssertionError()), WALLET, "EOA"
    )


def test_submit_defaults_to_paper_without_network(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr("quant.polymarket_execution._now_ms", lambda: NOW)
    result = submit_single_order(market(), book(), order(), limits())
    assert result["live_eligible"] is False


def test_live_fok_exact_shares_and_durable_intent(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    path = tmp_path / "orders.sqlite"
    sdk = FakeSDK()
    session = live_session(monkeypatch, sdk)
    original = sdk.post_order

    def post(signed: SignedOrder) -> AcceptedOrder:
        with sqlite3.connect(path) as connection:
            assert connection.execute("SELECT status FROM orders").fetchone() == ("submitting",)
        return original(signed)

    monkeypatch.setattr(sdk, "post_order", post)
    with Journal(path, WALLET) as journal:
        result = submit_single_order(market(), book(), order(), limits(), live=True, session=session, journal=journal)
        assert result["status"] == "accepted"
        assert journal.get("first")[0] == "accepted"
        with pytest.raises(ExecutionError, match="unresolved"):
            journal.begin("second", {}, NOW)
    assert sdk.post_calls == 1
    assert sdk.signed is not None
    assert (sdk.signed.order_type, sdk.signed.maker_amount, sdk.signed.taker_amount) == ("FOK", 5_000_000, 10_000_000)
    endpoint, payload = build_post_order_request(sdk.signed, owner_api_key="test-key")
    assert endpoint == "/order"
    assert payload["orderType"] == "FOK"
    assert payload["order"]["makerAmount"] == "5000000"
    assert payload["order"]["takerAmount"] == "10000000"
    assert payload["order"]["signature"] == "0x" + "1" * 130
    assert payload["deferExec"] is False
    assert "postOnly" not in payload


def test_interrupted_submission_checkpoint_stays_locked_after_restart(tmp_path: Path) -> None:
    path = tmp_path / "orders.sqlite"
    with Journal(path, WALLET) as journal:
        journal.begin("first", {"shares": "10"}, NOW)
        journal._mark_submitting("first")

    with Journal(path, WALLET) as journal:
        assert journal.get("first") == ("submitting", None, {"shares": "10"})
        with pytest.raises(ExecutionError, match="transition"):
            journal._record_submission("first", "rejected")
        with pytest.raises(ExecutionError, match="unresolved"):
            journal.begin("second", {}, NOW)


def test_checkpoint_failure_never_posts(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    sdk = FakeSDK()
    session = live_session(monkeypatch, sdk)

    def fail_checkpoint(client_id: str) -> None:
        raise sqlite3.OperationalError("checkpoint failed")

    path = tmp_path / "orders.sqlite"
    with Journal(path, WALLET) as journal:
        monkeypatch.setattr(journal, "_mark_submitting", fail_checkpoint)
        with pytest.raises(ExecutionError, match="checkpoint"):
            submit_single_order(market(), book(), order(), limits(), live=True, session=session, journal=journal)

    assert sdk.post_calls == 0
    with Journal(path, WALLET) as journal:
        assert journal.get("first")[0] == "prepared"
        with pytest.raises(ExecutionError, match="unresolved"):
            journal.begin("second", {}, NOW)


def test_expiry_during_checkpoint_never_posts(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    sdk = FakeSDK()
    session = live_session(monkeypatch, sdk)
    with Journal(tmp_path / "orders.sqlite", WALLET) as journal:
        mark_submitting = journal._mark_submitting

        def checkpoint_then_expire(client_id: str) -> None:
            mark_submitting(client_id)
            monkeypatch.setattr("quant.polymarket_execution._now_ms", lambda: NOW + limits().max_age_ms + 1)

        monkeypatch.setattr(journal, "_mark_submitting", checkpoint_then_expire)
        with pytest.raises(ExecutionError, match="expired at the submission checkpoint"):
            submit_single_order(market(), book(), order(), limits(), live=True, session=session, journal=journal)

        assert journal.get("first")[0] == "submitting"
    assert sdk.post_calls == 0


def test_timeout_is_sanitized_and_persistently_locked(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    sdk = FakeSDK()
    sdk.fail = True
    session = live_session(monkeypatch, sdk)
    path = tmp_path / "orders.sqlite"
    with Journal(path, WALLET) as journal:
        with pytest.raises(ExecutionError, match="unknown") as error:
            submit_single_order(market(), book(), order(), limits(), live=True, session=session, journal=journal)
        assert "secret" not in str(error.value)
        assert journal.get("first")[0] == "unknown"
    with Journal(path, WALLET) as journal:
        with pytest.raises(ExecutionError, match="unresolved"):
            journal.begin("new", {}, NOW)
    assert sdk.post_calls == 1


@pytest.mark.parametrize(
    "field,value", [("collateral", "5"), ("collateral_allowance", "0"), ("total_position_shares", "99")]
)
def test_live_buy_rejects_account_risk(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, field: str, value: str) -> None:
    sdk = FakeSDK()
    state = snapshot()
    if field == "collateral":
        state = replace(state, collateral=Decimal(value))
    elif field == "collateral_allowance":
        state = replace(state, collateral_allowance=Decimal(value))
    else:
        state = replace(state, total_position_shares=Decimal(value))
    session = live_session(monkeypatch, sdk, state)
    with Journal(tmp_path / "orders.sqlite", WALLET) as journal:
        with pytest.raises(ExecutionError):
            submit_single_order(market(), book(), order(), limits(), live=True, session=session, journal=journal)
    assert sdk.post_calls == 0


def test_naked_sell_rejected(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    sdk = FakeSDK()
    session = live_session(monkeypatch, sdk, replace(snapshot(), inventory=Decimal("0")))
    sell = replace(order(), side="SELL", limit_price=Decimal("0.49"))
    with Journal(tmp_path / "orders.sqlite", WALLET) as journal:
        with pytest.raises(ExecutionError, match="inventory"):
            submit_single_order(market(), book(), sell, limits(), live=True, session=session, journal=journal)
    assert sdk.post_calls == 0


@pytest.mark.parametrize("active", [True, False])
def test_real_sdk_factory_only_reads_existing_credentials(monkeypatch: pytest.MonkeyPatch, active: bool) -> None:
    # Public synthetic key, used only for offline constructor tests. Never funded.
    test_key = bytes([1]) * 32
    test_wallet = Account.from_key(test_key).address
    for name, value in {
        "POLYMARKET_WALLET_ADDRESS": test_wallet,
        "POLYMARKET_PRIVATE_KEY": test_key.hex(),
        "POLYMARKET_API_KEY": "existing-test-key",
        "POLYMARKET_API_SECRET": "dGVzdA==",
        "POLYMARKET_API_PASSPHRASE": "test-only",
    }.items():
        monkeypatch.setenv(name, value)
    monkeypatch.setattr("quant.polymarket_execution.check_geoblock", lambda: None)
    requests: list[tuple[str, str]] = []

    def request(self: httpx.Client, method: str, url: str, **kwargs: object) -> httpx.Response:
        requests.append((method, str(url)))
        assert (method, url) == ("GET", "/auth/api-keys")
        return httpx.Response(
            200,
            json={"apiKeys": ["existing-test-key"] if active else []},
            request=httpx.Request(method, "https://example.test/auth/api-keys"),
        )

    monkeypatch.setattr(httpx.Client, "request", request)
    if active:
        session = create_live_session(
            live=True, wallet_type="EOA", verify_market=lambda sdk, expected: (_ for _ in ()).throw(AssertionError())
        )
        assert session.wallet == test_wallet.lower()
        session.sdk.close()
    else:
        with pytest.raises(ExecutionError, match="no credentials were created"):
            create_live_session(
                live=True,
                wallet_type="EOA",
                verify_market=lambda sdk, expected: (_ for _ in ()).throw(AssertionError()),
            )
    assert requests == [("GET", "/auth/api-keys")]
    for name in ("polymarket", "httpx", "httpcore", "hpack"):
        assert logging.getLogger(name).level == logging.CRITICAL


def test_wrong_signed_amount_never_posts(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    sdk = FakeSDK()
    session = live_session(monkeypatch, sdk)
    original = sdk.create_limit_order
    monkeypatch.setattr(sdk, "create_limit_order", lambda **kwargs: replace(original(**kwargs), taker_amount=1))
    with Journal(tmp_path / "orders.sqlite", WALLET) as journal:
        with pytest.raises(ExecutionError, match="no request sent"):
            submit_single_order(market(), book(), order(), limits(), live=True, session=session, journal=journal)
        assert journal.get("first")[0] == "rejected"
    assert sdk.post_calls == 0


def test_accepted_cannot_be_cleared_through_submission_transition(tmp_path: Path) -> None:
    with Journal(tmp_path / "orders.sqlite", WALLET) as journal:
        journal.begin("first", {}, NOW)
        journal._mark_submitting("first")
        journal._record_submission("first", "accepted", "0x" + "c" * 64)
        with pytest.raises(ExecutionError, match="transition"):
            journal._record_submission("first", "rejected")
        with pytest.raises(ExecutionError, match="transition"):
            journal._record_submission("first", "confirmed")


def test_journal_repairs_existing_file_permissions(tmp_path: Path) -> None:
    path = tmp_path / "orders.sqlite"
    path.touch(mode=0o644)
    with Journal(path, WALLET):
        assert path.stat().st_mode & 0o777 == 0o600


@pytest.mark.parametrize("selected", [Decimal("1"), Decimal("0"), Decimal("12")])
def test_snapshot_preserves_other_positions_when_inventory_is_ahead(
    monkeypatch: pytest.MonkeyPatch, selected: Decimal
) -> None:
    monkeypatch.setattr("quant.polymarket_execution._now_ms", lambda: NOW)
    positions = [SimpleNamespace(wallet=WALLET, asset_id=str(int(TOKEN) + 1), current_size=Decimal("90"))]
    if selected:
        positions.append(SimpleNamespace(wallet=WALLET, asset_id=TOKEN, current_size=selected))

    def balances(**kwargs: object) -> SimpleNamespace:
        return SimpleNamespace(
            balance=10_000_000 if kwargs["asset_type"] == "CONDITIONAL" else 1_000_000_000,
            allowances={"0xe111180000d2663c0091e4f400237545b87b996b": 1_000_000_000},
        )

    sdk = SimpleNamespace(
        wallet=WALLET,
        wallet_type="EOA",
        list_open_orders=lambda: SimpleNamespace(first_page=lambda: SimpleNamespace(items=[], has_more=False)),
        get_order_book=lambda **kwargs: SimpleNamespace(
            neg_risk=False,
            timestamp=datetime.fromtimestamp(NOW / 1000, UTC),
            condition_id=market().condition_id,
            token_id=TOKEN,
            tick_size=market().tick_size,
            min_order_size=market().min_shares,
            bids=[Level(Decimal("0.48"), Decimal("5")), Level(Decimal("0.49"), Decimal("5"))],
            asks=[Level(Decimal("0.51"), Decimal("5")), Level(Decimal("0.50"), Decimal("5"))],
        ),
        get_balance_allowance=balances,
        list_positions=lambda **kwargs: SimpleNamespace(iter_items=lambda: iter(positions)),
    )
    session = LiveSession(
        cast(SecureClient, sdk), lambda sdk, expected: VerifiedMarket(expected, NOW, True), WALLET, "EOA"
    )
    result = session.snapshot(market(), "up")
    assert result.total_position_shares == Decimal("90") + max(selected, Decimal("10"))
    assert result.book.bids[0].price == Decimal("0.49")
    assert result.book.asks[0].price == Decimal("0.50")


def test_exchange_rejection_keeps_account_locked(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    from polymarket.models.clob.order_response import RejectedOrder

    sdk = FakeSDK()
    session = live_session(monkeypatch, sdk)
    response = RejectedOrder.model_validate({"ok": False, "code": "fok_not_filled", "message": "test"})
    monkeypatch.setattr(sdk, "post_order", lambda signed: response)
    with Journal(tmp_path / "orders.sqlite", WALLET) as journal:
        result = submit_single_order(market(), book(), order(), limits(), live=True, session=session, journal=journal)
        assert result["status"] == "unknown"
        with pytest.raises(ExecutionError, match="unresolved"):
            journal.begin("second", {}, NOW)


@pytest.mark.parametrize(
    "payload",
    [
        b'{"blocked":true,"ip":"test","country":"US","region":"NY"}',
        b'{"blocked":false,"blocked":false,"ip":"test","country":"US","region":"NY"}',
        b'{"blocked":false,"ip":"test","country":"US","region":NaN}',
        b"{}",
        b"x" * 4097,
    ],
)
def test_geoblock_rejects_blocked_unknown_or_malformed(monkeypatch: pytest.MonkeyPatch, payload: bytes) -> None:
    monkeypatch.setattr("quant.polymarket_execution.urlopen", lambda *args, **kwargs: io.BytesIO(payload))
    with pytest.raises(ExecutionError):
        check_geoblock()


def test_geoblock_http451_is_not_retried(monkeypatch: pytest.MonkeyPatch) -> None:
    attempts = 0

    def denied(*args: object, **kwargs: object) -> object:
        nonlocal attempts
        attempts += 1
        raise HTTPError("https://example.test", 451, "legal restrictions", Message(), None)

    monkeypatch.setattr("quant.polymarket_execution.urlopen", denied)
    with pytest.raises(ExecutionError, match="disabled"):
        check_geoblock()
    assert attempts == 1


def test_owned_sell_can_reduce_exposure_to_cap(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    sdk = FakeSDK()
    state = replace(
        snapshot(), inventory=Decimal("120"), inventory_allowance=Decimal("200"), total_position_shares=Decimal("120")
    )
    session = live_session(monkeypatch, sdk, state)
    sell = replace(order(), side="SELL", shares=Decimal("30"), limit_price=Decimal("0.49"))
    with Journal(tmp_path / "orders.sqlite", WALLET) as journal:
        result = submit_single_order(
            market(),
            book(),
            sell,
            replace(limits(), max_order_cash=Decimal("500")),
            live=True,
            session=session,
            journal=journal,
        )
    assert result["status"] == "accepted"
    assert sdk.signed is not None
    assert (sdk.signed.maker_amount, sdk.signed.taker_amount) == (30_000_000, 14_700_000)
