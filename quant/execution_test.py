from __future__ import annotations

import logging
from dataclasses import replace
from datetime import UTC, datetime, timedelta
from decimal import Decimal
from pathlib import Path
from typing import cast

import pytest
from hyperliquid.utils.signing import OrderRequest, OrderType, order_request_to_order_wire
from hyperliquid.utils.types import Cloid

from quant.execution import (
    OrderJournal,
    OrderRejected,
    RiskContext,
    SubmissionError,
    arm_cancel_deadline,
    create_exchange,
    new_client_id,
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
    return RiskContext(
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


def test_submission_persists_before_exchange_call(tmp_path: Path) -> None:
    journal = journal_at(tmp_path / "journal.sqlite3")
    exchange = ExchangeStub()
    now = datetime.now(UTC)
    result = submit_limit_order(exchange, journal, order(), now=now, live=True, risk=risk_context(now))
    assert result.outcome == "filled"
    assert exchange.orders
    assert journal.unresolved() == (result.client_id,)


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
            risk=risk_context(now),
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
    context = risk_context(now)
    context = replace(
        context,
        account=replace(
            context.account, positions={"BTC": Decimal("0.01")}, marks={"BTC": Decimal("100000")}, halted=True
        ),
    )
    exit_order = replace(order(), side="sell", reduce_only=True)
    result = submit_limit_order(ExchangeStub(), journal, exit_order, now=now, live=True, risk=context)
    assert result.outcome == "filled"


@pytest.mark.parametrize("status", ["triggered", "invented"])
def test_unsupported_reconciliation_status_stays_unresolved(tmp_path: Path, status: str) -> None:
    now = datetime.now(UTC)
    journal = journal_at(tmp_path / "journal.sqlite3")
    request = order()
    journal.record_intent(request, now)
    with pytest.raises(SubmissionError, match="Unsupported"):
        journal.reconcile(InfoStub(request, status=status), request.client_id, now=now)
    assert journal.unresolved() == (request.client_id,)
