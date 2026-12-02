from __future__ import annotations

import logging
import sqlite3
import time
from dataclasses import replace
from datetime import UTC, datetime, timedelta
from decimal import Decimal
from pathlib import Path
from typing import cast

import pytest
from hyperliquid.utils.signing import OrderRequest, OrderType, order_request_to_order_wire
from hyperliquid.utils.types import Cloid

from quant import execution as execution_module
from quant.account import AccountSnapshot, ClockEvidence, Venue
from quant.account_test import baseline
from quant.execution import (
    OrderJournal,
    OrderRejected,
    RiskContext,
    SubmissionError,
    arm_cancel_deadline,
    cancel_order,
    create_exchange,
    new_client_id,
    reconcile_restart,
    submit_limit_order,
)
from quant.risk import Account, Instrument, Order, Quote, RiskError, RiskLimits


class ExchangeStub:
    network = "testnet"
    account_address = "0x" + "0" * 40

    def __init__(self, response: dict[str, object] | None = None, raises: bool = False) -> None:
        self.response = response if response is not None else filled_response()
        self.raises = raises
        self.orders: list[tuple[object, ...]] = []
        self.deadline: int | None = None

    def order(self, *args: object) -> dict[str, object]:
        request: OrderRequest = {
            "coin": cast(str, args[0]),
            "is_buy": cast(bool, args[1]),
            "sz": cast(float, args[2]),
            "limit_px": cast(float, args[3]),
            "order_type": cast(OrderType, args[4]),
            "reduce_only": cast(bool, args[5]),
            "cloid": cast(Cloid, args[6]),
        }
        order_request_to_order_wire(request, 0)
        self.orders.append(args)
        if self.raises:
            raise OSError("network down")
        return self.response

    def schedule_cancel(self, time: int | None) -> dict[str, object]:
        self.deadline = time
        return {"status": "ok", "response": {"type": "default"}}

    def cancel_by_cloid(self, name: str, cloid: Cloid) -> object:
        return {"status": "ok", "response": {"type": "cancel", "data": {"statuses": ["success"]}}}


def filled_response() -> dict[str, object]:
    return {
        "status": "ok",
        "response": {
            "type": "order",
            "data": {"statuses": [{"filled": {"oid": 1, "totalSz": "0.01", "avgPx": "100000"}}]},
        },
    }


def journal_at(path: Path) -> OrderJournal:
    return OrderJournal(path, network="testnet", account_address=ExchangeStub.account_address)


def order() -> Order:
    return Order(new_client_id(), "BTC", "buy", Decimal("0.01"), Decimal("100000"))


def risk_context(now: datetime) -> RiskContext:
    context = RiskContext(
        Instrument("BTC", 2),
        Quote("BTC", Decimal("99999"), Decimal("100001"), now),
        Account(Decimal("10000"), {}, (), {}, Decimal("0"), now),
        RiskLimits(
            frozenset({"BTC"}),
            Decimal("2000"),
            Decimal("5000"),
            Decimal("5000"),
            Decimal("100"),
            10,
            10,
            Decimal("0.01"),
        ),
    )
    return replace(
        context,
        snapshot=AccountSnapshot(
            "testnet", ExchangeStub.account_address, context.account, ClockEvidence(now, now, time.monotonic()), now
        ),
    )


def test_submission_persists_before_exchange_call(tmp_path: Path) -> None:
    journal = journal_at(tmp_path / "journal.sqlite3")
    exchange = ExchangeStub()
    now = datetime.now(UTC)
    result = submit_limit_order(exchange, journal, order(), now=now, live=True, risk=risk_context(now))
    assert result.outcome == "filled"
    assert exchange.orders
    assert journal.unresolved() == (result.client_id,)


def test_submission_rejects_unverified_caller_account(tmp_path: Path) -> None:
    now = datetime.now(UTC)
    exchange = ExchangeStub()
    with pytest.raises(SubmissionError, match="authoritative account snapshot"):
        submit_limit_order(
            exchange,
            journal_at(tmp_path / "journal.sqlite3"),
            order(),
            now=now,
            live=True,
            risk=replace(risk_context(now), snapshot=None),
        )
    assert not exchange.orders


def test_network_failure_remains_unresolved(tmp_path: Path) -> None:
    journal = journal_at(tmp_path / "journal.sqlite3")
    request = order()
    now = datetime.now(UTC)
    with pytest.raises(SubmissionError, match="reconcile"):
        submit_limit_order(ExchangeStub(raises=True), journal, request, now=now, live=True, risk=risk_context(now))
    assert journal.unresolved() == (request.client_id,)


def test_rejects_implicit_live_mode(tmp_path: Path) -> None:
    now = datetime.now(UTC)
    with pytest.raises(SubmissionError, match="explicit live mode"):
        submit_limit_order(
            ExchangeStub(),
            journal_at(tmp_path / "journal.sqlite3"),
            order(),
            now=now,
            live=False,
            risk=replace(risk_context(now), snapshot=None),
        )


def test_risk_failure_prevents_journaling_or_submission(tmp_path: Path) -> None:
    now = datetime.now(UTC)
    exchange = ExchangeStub()
    rejected_context = RiskContext(
        Instrument("BTC", 2),
        Quote("BTC", Decimal("99999"), Decimal("100001"), now),
        Account(Decimal("10000"), {}, (), {}, Decimal("0"), now),
        RiskLimits(
            frozenset({"ETH"}),
            Decimal("2000"),
            Decimal("5000"),
            Decimal("5000"),
            Decimal("100"),
            10,
            10,
            Decimal("0.01"),
        ),
    )
    with pytest.raises(RiskError, match="allowed"):
        submit_limit_order(
            exchange,
            journal_at(tmp_path / "journal.sqlite3"),
            order(),
            now=now,
            live=True,
            risk=rejected_context,
        )
    assert exchange.orders == []


def test_dead_man_switch_rejects_short_deadline() -> None:
    with pytest.raises(ValueError, match="at least 5"):
        arm_cancel_deadline(ExchangeStub(), now=datetime.now(UTC), after=timedelta(seconds=4))


def test_nested_order_error_is_not_success(tmp_path: Path) -> None:
    response: dict[str, object] = {
        "status": "ok",
        "response": {"type": "order", "data": {"statuses": [{"error": "rejected"}]}},
    }
    now = datetime.now(UTC)
    with pytest.raises(OrderRejected, match="rejected"):
        submit_limit_order(
            ExchangeStub(response),
            journal_at(tmp_path / "journal.sqlite3"),
            order(),
            now=now,
            live=True,
            risk=risk_context(now),
        )


@pytest.mark.parametrize(
    "response",
    [
        {},
        {"status": "ok"},
        {"status": "unknown", "response": {}},
        {"status": "ok", "response": {"type": "cancel", "data": {"statuses": ["success"]}}},
        {"status": "ok", "response": {"type": "order", "data": {"statuses": []}}},
        {
            "status": "ok",
            "response": {
                "type": "order",
                "data": {"statuses": [{"filled": {"oid": True, "totalSz": "1", "avgPx": "1"}}]},
            },
        },
        {
            "status": "ok",
            "response": {
                "type": "order",
                "data": {"statuses": [{"filled": {"oid": 1, "totalSz": "NaN", "avgPx": "1"}}]},
            },
        },
    ],
)
def test_malformed_response_remains_unknown(tmp_path: Path, response: dict[str, object]) -> None:
    now = datetime.now(UTC)
    journal = journal_at(tmp_path / "journal.sqlite3")
    with pytest.raises(SubmissionError):
        submit_limit_order(ExchangeStub(response), journal, order(), now=now, live=True, risk=risk_context(now))
    assert len(journal.unresolved()) == 1


def test_accepted_order_blocks_second_order_until_reconciled(tmp_path: Path) -> None:
    now = datetime.now(UTC)
    journal = journal_at(tmp_path / "journal.sqlite3")
    exchange = ExchangeStub()
    submit_limit_order(exchange, journal, order(), now=now, live=True, risk=risk_context(now))
    with pytest.raises(SubmissionError, match="reconcile"):
        submit_limit_order(exchange, journal, order(), now=now, live=True, risk=risk_context(now))
    assert len(exchange.orders) == 1


def test_unknown_order_blocks_new_exposure(tmp_path: Path) -> None:
    now = datetime.now(UTC)
    journal = journal_at(tmp_path / "journal.sqlite3")
    journal.record_intent(order(), now)
    exchange = ExchangeStub()
    with pytest.raises(SubmissionError, match="reconcile"):
        submit_limit_order(exchange, journal, order(), now=now, live=True, risk=risk_context(now))
    assert not exchange.orders


def test_gtc_requires_confirmed_deadline_before_order(tmp_path: Path) -> None:
    response: dict[str, object] = {
        "status": "ok",
        "response": {"type": "order", "data": {"statuses": [{"resting": {"oid": 1}}]}},
    }
    exchange = ExchangeStub(response)
    now = datetime.now(UTC)
    submit_limit_order(
        exchange,
        journal_at(tmp_path / "journal.sqlite3"),
        order(),
        now=now,
        live=True,
        risk=risk_context(now),
        time_in_force="Gtc",
    )
    assert exchange.deadline == int((now + timedelta(seconds=30)).timestamp() * 1000)


def test_default_order_is_ioc_with_real_sdk_cloid(tmp_path: Path) -> None:
    exchange = ExchangeStub()
    now = datetime.now(UTC)
    submit_limit_order(
        exchange, journal_at(tmp_path / "journal.sqlite3"), order(), now=now, live=True, risk=risk_context(now)
    )
    assert exchange.orders[0][4] == {"limit": {"tif": "Ioc"}}
    assert isinstance(exchange.orders[0][6], Cloid)


def test_journal_excludes_second_owner(tmp_path: Path) -> None:
    path = tmp_path / "journal.sqlite3"
    first = journal_at(path)
    try:
        with pytest.raises(SubmissionError, match="owns"):
            journal_at(path)
    finally:
        first.close()


def test_journal_rejects_another_network(tmp_path: Path) -> None:
    path = tmp_path / "journal.sqlite3"
    journal_at(path).close()
    with pytest.raises(SubmissionError, match="binding"):
        OrderJournal(path, network="mainnet", account_address=ExchangeStub.account_address)


@pytest.mark.parametrize("timeout", [0.0, -1.0, float("nan"), float("inf"), 31.0])
def test_invalid_timeout_rejected_before_reading_credentials(timeout: float) -> None:
    with pytest.raises(ValueError, match="timeout"):
        create_exchange(network="testnet", account_address=ExchangeStub.account_address, timeout_seconds=timeout)


class InfoStub:
    base_url = "https://api.hyperliquid-testnet.xyz"

    def __init__(self, request: Order, *, status: str = "filled", missing: bool = False) -> None:
        self.request = request
        self.status = status
        self.missing = missing

    def query_order_by_cloid(self, user: str, cloid: Cloid) -> object:
        assert user == ExchangeStub.account_address
        assert cloid.to_raw() == self.request.client_id
        if self.missing:
            return {"status": "unknownOid"}
        return {
            "status": "order",
            "order": {
                "status": self.status,
                "statusTimestamp": 1,
                "order": {
                    "coin": self.request.coin,
                    "side": "B",
                    "cloid": self.request.client_id,
                    "reduceOnly": False,
                    "limitPx": str(self.request.limit_price),
                    "origSz": str(self.request.quantity),
                },
            },
        }


def test_reconciliation_requires_new_account_snapshot(tmp_path: Path) -> None:
    journal = journal_at(tmp_path / "journal.sqlite3")
    now = datetime.now(UTC)
    request = order()
    submit_limit_order(ExchangeStub(), journal, request, now=now, live=True, risk=risk_context(now))
    assert journal.reconcile(InfoStub(request), request.client_id, now=now) == "filled"
    with pytest.raises(SubmissionError, match="Refresh"):
        submit_limit_order(ExchangeStub(), journal, order(), now=now, live=True, risk=risk_context(now))
    later = now + timedelta(seconds=1)
    submit_limit_order(ExchangeStub(), journal, order(), now=later, live=True, risk=risk_context(later))


def test_missing_exchange_order_does_not_clear_uncertainty(tmp_path: Path) -> None:
    journal = journal_at(tmp_path / "journal.sqlite3")
    now = datetime.now(UTC)
    request = order()
    journal.record_intent(request, now)
    with pytest.raises(SubmissionError, match="do not resend"):
        journal.reconcile(InfoStub(request, missing=True), request.client_id, now=now)
    assert journal.unresolved() == (request.client_id,)


def test_real_sdk_signs_offline_without_logging_payload(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    from hyperliquid.api import API

    # Public deterministic test scalar; never read an operator credential.
    test_key = (1).to_bytes(32, "big").hex()
    monkeypatch.setenv("HYPERLIQUID_PRIVATE_KEY", test_key)
    calls: list[tuple[str, object]] = []

    def post(self: object, url_path: str, payload: object = None) -> object:
        calls.append((url_path, payload))
        if url_path == "/info" and isinstance(payload, dict):
            if payload["type"] == "spotMeta":
                return {"universe": [], "tokens": []}
            if payload["type"] == "meta":
                return {"universe": [{"name": "BTC", "szDecimals": 2}]}
        if url_path == "/exchange":
            return filled_response()
        raise AssertionError("unexpected SDK network request")

    monkeypatch.setattr(API, "post", post)
    caplog.set_level(logging.DEBUG)
    exchange = create_exchange(network="testnet", account_address=ExchangeStub.account_address)
    now = datetime.now(UTC)
    request = order()
    result = submit_limit_order(
        exchange, journal_at(tmp_path / "journal.sqlite3"), request, now=now, live=True, risk=risk_context(now)
    )
    assert result.outcome == "filled"
    assert calls[-1][0] == "/exchange"
    payload = cast(dict[str, object], calls[-1][1])
    action = cast(dict[str, object], payload["action"])
    wire = cast(list[dict[str, object]], action["orders"])[0]
    assert wire["c"] == request.client_id
    assert "signature" in payload
    assert test_key not in repr(exchange)
    assert "signature" not in caplog.text


def test_failed_cancel_deadline_prevents_order(tmp_path: Path) -> None:
    class CancelFailure(ExchangeStub):
        def schedule_cancel(self, time: int | None) -> dict[str, object]:
            return {"status": "err", "response": "rejected"}

    now = datetime.now(UTC)
    exchange = CancelFailure()
    journal = journal_at(tmp_path / "journal.sqlite3")
    with pytest.raises(SubmissionError, match="deadline"):
        submit_limit_order(exchange, journal, order(), now=now, live=True, risk=risk_context(now), time_in_force="Gtc")
    assert not exchange.orders
    assert journal.unresolved() == ()


def test_rejected_order_does_not_leave_unknown_state(tmp_path: Path) -> None:
    now = datetime.now(UTC)
    journal = journal_at(tmp_path / "journal.sqlite3")
    with pytest.raises(OrderRejected):
        submit_limit_order(
            ExchangeStub({"status": "err", "response": "rejected"}),
            journal,
            order(),
            now=now,
            live=True,
            risk=risk_context(now),
        )
    assert journal.unresolved() == ()


def test_float_conversion_failure_never_creates_intent(tmp_path: Path) -> None:
    now = datetime.now(UTC)
    request = replace(order(), quantity=Decimal("123456789123456789"), limit_price=Decimal(1))
    context = risk_context(now)
    context = replace(
        context,
        quote=Quote("BTC", Decimal(1), Decimal(1), now),
        limits=replace(
            context.limits,
            max_order_usd=Decimal("1e24"),
            max_position_usd=Decimal("1e24"),
            max_gross_usd=Decimal("1e24"),
        ),
    )
    journal = journal_at(tmp_path / "journal.sqlite3")
    exchange = ExchangeStub()
    with pytest.raises(SubmissionError, match="represented exactly"):
        submit_limit_order(exchange, journal, request, now=now, live=True, risk=context)
    assert journal.unresolved() == ()
    assert not exchange.orders


def test_reduce_only_exit_remains_available_after_unknown_order(tmp_path: Path) -> None:
    now = datetime.now(UTC)
    journal = journal_at(tmp_path / "journal.sqlite3")
    journal.record_intent(order(), now)
    journal.halt("operator stop")
    context = risk_context(now)
    context = replace(
        context,
        account=replace(
            context.account, positions={"BTC": Decimal("0.01")}, marks={"BTC": Decimal("100000")}, halted=True
        ),
    )
    exit_order = replace(order(), side="sell", reduce_only=True)
    assert context.snapshot is not None
    context = replace(context, snapshot=replace(context.snapshot, account=context.account))
    result = submit_limit_order(ExchangeStub(), journal, exit_order, now=now, live=True, risk=context)
    assert result.outcome == "filled"


def test_durable_halt_blocks_exposure_until_explicit_release(tmp_path: Path) -> None:
    path = tmp_path / "journal.sqlite3"
    journal = journal_at(path)
    journal.halt("operator stop")
    journal.close()
    journal = journal_at(path)
    exchange = ExchangeStub()
    now = datetime.now(UTC)
    context = risk_context(now)
    with pytest.raises(SubmissionError, match="halted"):
        submit_limit_order(exchange, journal, order(), now=now, live=True, risk=context, time_in_force="Gtc")
    assert not exchange.orders
    assert exchange.deadline is None
    assert journal.unresolved() == ()

    assert context.snapshot is not None
    journal.release_halt(context.snapshot, maximum_age=10)
    journal.close()
    journal = journal_at(path)
    submit_limit_order(exchange, journal, order(), now=datetime.now(UTC), live=True, risk=context)
    journal.close()
    with sqlite3.connect(path) as connection:
        assert connection.execute("SELECT event, reason FROM halt_events ORDER BY id").fetchall() == [
            ("halt", "operator stop"),
            ("release", None),
        ]


def test_unreadable_halt_state_blocks_exposure(tmp_path: Path) -> None:
    path = tmp_path / "journal.sqlite3"
    journal = journal_at(path)
    with sqlite3.connect(path) as connection:
        connection.execute("ALTER TABLE halt_events RENAME TO unavailable_halt_events")
    exchange = ExchangeStub()
    now = datetime.now(UTC)
    with pytest.raises(SubmissionError, match="Cannot verify journal halt state"):
        submit_limit_order(exchange, journal, order(), now=now, live=True, risk=risk_context(now))
    assert not exchange.orders
    assert journal.unresolved() == ()
    journal.close()


def test_release_requires_empty_intents_and_snapshot_after_reconciliation(tmp_path: Path) -> None:
    journal = journal_at(tmp_path / "journal.sqlite3")
    request = order()
    journal.record_intent(request, datetime.now(UTC))
    journal.halt("operator stop")
    context = risk_context(datetime.now(UTC))
    assert context.snapshot is not None
    with pytest.raises(SubmissionError, match="Unresolved intent"):
        journal.release_halt(context.snapshot, maximum_age=10)
    journal.reconcile(InfoStub(request), request.client_id, now=datetime.now(UTC))
    with pytest.raises(SubmissionError, match="after reconciliation"):
        journal.release_halt(context.snapshot, maximum_age=10)

    context = risk_context(datetime.now(UTC))
    assert context.snapshot is not None
    with pytest.raises(SubmissionError, match="binding mismatch"):
        journal.release_halt(replace(context.snapshot, network="mainnet"), maximum_age=10)
    stale = replace(context.snapshot, clock=replace(context.snapshot.clock, monotonic_at=time.monotonic() - 11))
    with pytest.raises(SubmissionError, match="stale"):
        journal.release_halt(stale, maximum_age=10)
    with pytest.raises(SubmissionError, match="halted"):
        journal.assert_context(ExchangeStub(), context.account, reduce_only=False)
    journal.release_halt(context.snapshot, maximum_age=10)
    journal.close()


def test_release_rejects_snapshot_taken_before_latest_halt(tmp_path: Path) -> None:
    journal = journal_at(tmp_path / "journal.sqlite3")
    journal.halt("operator stop")
    snapshot = risk_context(datetime.now(UTC)).snapshot
    assert snapshot is not None
    journal.halt("renewed stop")
    with pytest.raises(SubmissionError, match="after the halt"):
        journal.release_halt(snapshot, maximum_age=10)
    journal.close()


@pytest.mark.parametrize("status", ["triggered", "invented"])
def test_unsupported_reconciliation_status_stays_unresolved(tmp_path: Path, status: str) -> None:
    now = datetime.now(UTC)
    journal = journal_at(tmp_path / "journal.sqlite3")
    request = order()
    journal.record_intent(request, now)
    with pytest.raises(SubmissionError, match="Unsupported"):
        journal.reconcile(InfoStub(request, status=status), request.client_id, now=now)
    assert journal.unresolved() == (request.client_id,)


@pytest.mark.parametrize("change", ["account", "network", "clock", "stale", "replaced"])
def test_submission_rejects_invalid_account_authority(tmp_path: Path, change: str) -> None:
    now = datetime.now(UTC)
    context = risk_context(now)
    assert context.snapshot is not None
    snapshot = context.snapshot
    if change == "account":
        snapshot = replace(snapshot, account_address="0x" + "1" * 40)
    elif change == "network":
        snapshot = replace(snapshot, network="mainnet")
    elif change == "clock":
        snapshot = replace(snapshot, clock=replace(snapshot.clock, received_at=now - timedelta(seconds=1)))
    elif change == "stale":
        snapshot = replace(snapshot, clock=replace(snapshot.clock, monotonic_at=time.monotonic() - 11))
    else:
        snapshot = replace(snapshot, account=replace(context.account, daily_pnl=Decimal("1")))
    context = replace(context, snapshot=snapshot)
    exchange = ExchangeStub()
    journal = journal_at(tmp_path / "journal.sqlite3")
    with pytest.raises(SubmissionError):
        submit_limit_order(exchange, journal, order(), now=now, live=True, risk=context)
    assert journal.unresolved() == ()
    assert not exchange.orders


def test_cancel_confirmation_still_requires_reconciliation(tmp_path: Path) -> None:
    journal = journal_at(tmp_path / "journal.sqlite3")
    request = order()
    journal.record_intent(request, datetime.now(UTC))
    journal.mark(request.client_id, "reconciled")

    class CancelExchange(ExchangeStub):
        def cancel_by_cloid(self, name: str, cloid: Cloid) -> object:
            assert journal.unresolved() == (request.client_id,)
            assert (name, cloid.to_raw()) == (request.coin, request.client_id)
            return super().cancel_by_cloid(name, cloid)

    cancel_order(CancelExchange(), journal, request.client_id, live=True)
    assert journal.unresolved() == (request.client_id,)


@pytest.mark.parametrize("failure", ["network", "malformed", "rejected", "per_order_error"])
def test_cancel_failure_remains_unresolved(tmp_path: Path, failure: str) -> None:
    journal = journal_at(tmp_path / "journal.sqlite3")
    request = order()
    journal.record_intent(request, datetime.now(UTC))

    class CancelExchange(ExchangeStub):
        def cancel_by_cloid(self, name: str, cloid: Cloid) -> object:
            if failure == "network":
                raise OSError("network down")
            if failure == "malformed":
                return {}
            if failure == "rejected":
                return {"status": "err", "response": "rejected"}
            return {"status": "ok", "response": {"type": "cancel", "data": {"statuses": [{"error": "missing"}]}}}

    with pytest.raises(SubmissionError):
        cancel_order(CancelExchange(), journal, request.client_id, live=True)
    assert journal.unresolved() == (request.client_id,)


@pytest.mark.parametrize("failure", ["live", "account", "network", "unknown"])
def test_cancel_preconditions_prevent_signed_action(tmp_path: Path, failure: str) -> None:
    journal = journal_at(tmp_path / "journal.sqlite3")
    request = order()
    journal.record_intent(request, datetime.now(UTC))

    class NeverCancel(ExchangeStub):
        def cancel_by_cloid(self, name: str, cloid: Cloid) -> object:
            pytest.fail("Must not contact signed exchange")

    exchange = NeverCancel()
    if failure == "account":
        exchange.account_address = "0x" + "1" * 40
    if failure == "network":
        exchange.network = "mainnet"
    with pytest.raises(SubmissionError):
        cancel_order(
            exchange, journal, new_client_id() if failure == "unknown" else request.client_id, live=failure != "live"
        )


def test_restart_reconciles_disk_intents_before_loading_account(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    path = tmp_path / "journal.sqlite3"
    journal = journal_at(path)
    request = order()
    journal.record_intent(request, datetime.now(UTC) - timedelta(seconds=1))
    journal.close()
    restarted = journal_at(path)

    def load(**kwargs: object) -> AccountSnapshot:
        assert restarted.unresolved() == ()
        assert kwargs["account_address"] == ExchangeStub.account_address
        context = risk_context(datetime.now(UTC))
        assert context.snapshot is not None
        return context.snapshot

    monkeypatch.setattr(execution_module, "load_account_snapshot", load)
    snapshot = reconcile_restart(InfoStub(request), restarted, baseline=baseline)
    assert snapshot.network == "testnet"
    assert restarted.unresolved() == ()


def test_restart_unknown_id_never_loads_account(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    journal = journal_at(tmp_path / "journal.sqlite3")
    request = order()
    journal.record_intent(request, datetime.now(UTC))

    def never_load(**kwargs: object) -> AccountSnapshot:
        pytest.fail("Snapshot must not hide unresolved intent")

    monkeypatch.setattr(execution_module, "load_account_snapshot", never_load)
    with pytest.raises(SubmissionError, match="do not resend"):
        reconcile_restart(InfoStub(request, missing=True), journal, baseline=baseline)
    assert journal.unresolved() == (request.client_id,)


def test_restart_rejects_exchange_state_older_than_reconciliation(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    journal = journal_at(tmp_path / "journal.sqlite3")
    now = datetime.now(UTC)
    request = order()
    journal.record_intent(request, now)
    context = risk_context(now)
    assert context.snapshot is not None
    stale = context.snapshot
    monkeypatch.setattr(execution_module, "load_account_snapshot", lambda **kwargs: stale)
    with pytest.raises(SubmissionError, match="Refresh account"):
        reconcile_restart(InfoStub(request), journal, baseline=baseline)


def test_slow_deadline_confirmation_requires_fresh_snapshot(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    now = datetime.now(UTC)
    context = risk_context(now)
    tick = time.monotonic()
    exchange = ExchangeStub()

    def delay(*args: object, **kwargs: object) -> None:
        monkeypatch.setattr(time, "monotonic", lambda: tick + 11)

    monkeypatch.setattr(execution_module, "arm_cancel_deadline", delay)
    journal = journal_at(tmp_path / "journal.sqlite3")
    with pytest.raises(SubmissionError, match="Clock evidence"):
        submit_limit_order(exchange, journal, order(), now=now, live=True, risk=context, time_in_force="Gtc")
    assert not exchange.orders
    assert journal.unresolved() == ()


def test_gtc_deadline_needs_five_seconds_remaining_even_with_long_risk_ages(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    now = datetime.now(UTC)
    context = risk_context(now)
    context = replace(context, limits=replace(context.limits, max_account_age_seconds=60, max_quote_age_seconds=60))
    assert context.snapshot is not None
    tick = context.snapshot.clock.monotonic_at

    class Later(datetime):
        @classmethod
        def now(cls, tz: object = None) -> Later:
            return cls.fromtimestamp((now + timedelta(seconds=26)).timestamp(), UTC)

    def delayed_ack(*args: object, **kwargs: object) -> None:
        monkeypatch.setattr(execution_module, "datetime", Later)
        monkeypatch.setattr(time, "monotonic", lambda: tick + 26)

    monkeypatch.setattr(execution_module, "arm_cancel_deadline", delayed_ack)
    journal = journal_at(tmp_path / "journal.sqlite3")
    exchange = ExchangeStub()
    with pytest.raises(SubmissionError, match="Cancellation deadline"):
        submit_limit_order(exchange, journal, order(), now=now, live=True, risk=context, time_in_force="Gtc")
    assert not exchange.orders
    assert journal.unresolved() == ()


def test_xyz_snapshot_cannot_authorize_native_submission(tmp_path: Path) -> None:
    journal = journal_at(tmp_path / "journal.sqlite3")
    exchange = ExchangeStub()
    now = datetime.now(UTC)
    risk = risk_context(now)
    assert risk.snapshot is not None
    xyz_risk = replace(risk, snapshot=replace(risk.snapshot, venue=Venue.XYZ))

    with pytest.raises(SubmissionError, match="native account snapshot"):
        submit_limit_order(exchange, journal, order(), now=now, live=True, risk=xyz_risk)

    assert not exchange.orders
    assert journal.unresolved() == ()


def daemon_journal_at(path: Path) -> OrderJournal:
    return OrderJournal(path, network="testnet", account_address=ExchangeStub.account_address, daemon=True)


@pytest.mark.parametrize("legacy_unbound", [False, True])
def test_daemon_refuses_existing_unversioned_journals(tmp_path: Path, legacy_unbound: bool) -> None:
    path = tmp_path / "journal.db"
    request = order()
    if legacy_unbound:
        connection = sqlite3.connect(path)
        try:
            connection.execute("CREATE TABLE orders (id TEXT)")
        finally:
            connection.close()
    else:
        journal = journal_at(path)
        try:
            journal.record_intent(request, datetime.now(UTC))
            with pytest.raises(SubmissionError, match="mode"):
                journal.venue_state("hyperliquid")
        finally:
            journal.close()
    previous = path.read_bytes()
    with pytest.raises(SubmissionError, match="schema"):
        daemon_journal_at(path)
    assert path.read_bytes() == previous
    if not legacy_unbound:
        journal = journal_at(path)
        try:
            assert journal.unresolved() == (request.client_id,)
        finally:
            journal.close()


@pytest.mark.parametrize("change", ["PRAGMA user_version=2", "DROP TABLE daemon_events"])
def test_daemon_refuses_unknown_or_incomplete_version(tmp_path: Path, change: str) -> None:
    path = tmp_path / "journal.db"
    daemon_journal_at(path).close()
    connection = sqlite3.connect(path)
    try:
        connection.execute(change)
    finally:
        connection.close()
    previous = path.read_bytes()
    with pytest.raises(SubmissionError, match="schema"):
        daemon_journal_at(path)
    assert path.read_bytes() == previous


def test_daemon_persists_venue_state_baselines_and_ordered_events(tmp_path: Path) -> None:
    path = tmp_path / "journal.db"
    now = datetime(2026, 12, 2, 1, tzinfo=UTC)
    first_baseline = replace(
        baseline(now),
        account_address=ExchangeStub.account_address,
        opening_equity=Decimal("101.000000000000000001"),
        net_transfers=Decimal("-0.1234567890123456789"),
    )
    journal = daemon_journal_at(path)
    try:
        with pytest.raises(SubmissionError, match="owns"):
            daemon_journal_at(path)
        assert journal.venue_state("hyperliquid") is None
        assert journal.daily_baseline("hyperliquid", now.date()) is None
        journal.save_venue_state("hyperliquid", {"running": True})
        journal.save_venue_state("hyperliquid", {"running": False})
        journal.save_venue_state("other", {"running": True})
        journal.save_daily_baseline("hyperliquid", first_baseline)
        journal.save_daily_baseline("hyperliquid", first_baseline)
        updated = replace(first_baseline, transfers_through=now + timedelta(seconds=1), net_transfers=Decimal("4.1"))
        journal.save_daily_baseline("hyperliquid", updated)
        first = journal.append_daemon_event("hyperliquid", now, "started", {})
        journal.append_daemon_event("other", now, "started", {})
        last = journal.append_daemon_event("hyperliquid", now, "paused", {"reason": "test"})
    finally:
        journal.close()

    with pytest.raises(SubmissionError, match="binding"):
        OrderJournal(path, network="mainnet", account_address=ExchangeStub.account_address, daemon=True)
    journal = daemon_journal_at(path)
    try:
        assert journal.venue_state("hyperliquid") == {"running": False}
        assert journal.venue_state("other") == {"running": True}
        assert journal.daily_baseline("hyperliquid", now.date()) == updated
        assert journal.daily_baseline("other", now.date()) is None
        assert [event.id for event in journal.daemon_events("hyperliquid", limit=1)] == [first]
        assert journal.daemon_events("hyperliquid", after_id=first) == (
            execution_module.DaemonEvent(last, "hyperliquid", now, "paused", {"reason": "test"}),
        )
        for conflict in (
            first_baseline,
            replace(updated, opening_equity=Decimal("99")),
            replace(updated, net_transfers=Decimal("99")),
        ):
            with pytest.raises(SubmissionError, match="conflicts"):
                journal.save_daily_baseline("hyperliquid", conflict)
        assert journal.daily_baseline("hyperliquid", now.date()) == updated
        with pytest.raises(ValueError):
            journal.save_daily_baseline("hyperliquid", replace(updated, net_transfers=Decimal("NaN")))
        with pytest.raises(ValueError):
            journal.append_daemon_event("hyperliquid", now.replace(tzinfo=None), "paused", {})
        with pytest.raises(ValueError):
            journal.save_venue_state("hyperliquid", {"value": float("nan")})
        assert journal.venue_state("hyperliquid") == {"running": False}
        assert len(journal.daemon_events("hyperliquid")) == 2
    finally:
        journal.close()
