from __future__ import annotations

import time
from copy import deepcopy
from dataclasses import replace
from datetime import UTC, datetime, timedelta
from decimal import Decimal
from typing import cast

import pytest

from quant import account as module
from quant.account import AccountSnapshotError, ClockEvidence, DailyBaseline, load_account_snapshot

ADDRESS = "0x" + "0" * 40


def baseline(at: datetime) -> DailyBaseline:
    return DailyBaseline("testnet", ADDRESS, at.date(), Decimal("10000"), Decimal(0), at)


def state(at: datetime, positions: list[object] | None = None) -> dict[str, object]:
    summary = {"accountValue": "9900", "totalMarginUsed": "100", "totalNtlPos": "1000", "totalRawUsd": "9900"}
    return {
        "assetPositions": positions if positions is not None else [position()],
        "crossMaintenanceMarginUsed": "50",
        "crossMarginSummary": summary.copy(),
        "marginSummary": summary,
        "time": int(at.timestamp() * 1000),
        "withdrawable": "9800",
    }


def position(coin: str = "BTC") -> dict[str, object]:
    return {
        "type": "oneWay",
        "position": {
            "coin": coin,
            "szi": "0.01",
            "positionValue": "1000",
            "entryPx": "100000",
            "cumFunding": {"allTime": "-1", "sinceChange": "-1", "sinceOpen": "-1"},
            "leverage": {"type": "cross", "value": 2},
            "liquidationPx": None,
            "marginUsed": "500",
            "maxLeverage": 50,
            "returnOnEquity": "0",
            "unrealizedPnl": "0",
        },
    }


def open_order(coin: str = "ETH", oid: int = 5) -> dict[str, object]:
    return {
        "coin": coin,
        "isPositionTpsl": False,
        "isTrigger": False,
        "limitPx": "2000",
        "oid": oid,
        "orderType": "Limit",
        "origSz": "1",
        "reduceOnly": False,
        "side": "A",
        "sz": "0.5",
        "timestamp": 1,
        "triggerCondition": "N/A",
        "triggerPx": "0.0",
    }


@pytest.fixture
def responses(monkeypatch: pytest.MonkeyPatch) -> dict[str, object]:
    result: dict[str, object] = {
        "userAbstraction": "disabled",
        "clearinghouseState": state(datetime.now(UTC)),
        "frontendOpenOrders": [open_order()],
        "allMids": {"BTC": "100010", "ETH": "2100"},
    }

    def post(network: str, payload: dict[str, object]) -> object:
        assert network == "testnet"
        if payload["type"] != "allMids":
            assert payload["user"] == ADDRESS
        return deepcopy(result[str(payload["type"])])

    monkeypatch.setattr(module, "_post", post)
    return result


@pytest.mark.parametrize("mode", ["unifiedAccount", "portfolioMargin", "dexAbstraction", True, None, "invented"])
def test_rejects_unsupported_account_modes(responses: dict[str, object], mode: object) -> None:
    responses["userAbstraction"] = mode
    with pytest.raises(AccountSnapshotError, match="segregated"):
        load_account_snapshot(network="testnet", account_address=ADDRESS, baseline=baseline)


@pytest.mark.parametrize(
    "field,value", [("time", True), ("time", -1), ("time", 1), ("assetPositions", {}), ("unexpected", 1)]
)
def test_rejects_malformed_or_stale_state(responses: dict[str, object], field: str, value: object) -> None:
    cast(dict[str, object], responses["clearinghouseState"])[field] = value
    with pytest.raises(AccountSnapshotError):
        load_account_snapshot(network="testnet", account_address=ADDRESS, baseline=baseline)


@pytest.mark.parametrize(
    "field,value",
    [("szi", "NaN"), ("positionValue", "-1"), ("coin", "xyz:TSLA"), ("szi", "0"), ("leverage", {}), ("extra", 1)],
)
def test_rejects_invalid_positions(responses: dict[str, object], field: str, value: object) -> None:
    invalid = position()
    cast(dict[str, object], invalid["position"])[field] = value
    cast(dict[str, object], responses["clearinghouseState"])["assetPositions"] = [invalid]
    with pytest.raises(AccountSnapshotError):
        load_account_snapshot(network="testnet", account_address=ADDRESS, baseline=baseline)


@pytest.mark.parametrize(
    "field,value",
    [
        ("oid", True),
        ("coin", "@1"),
        ("sz", "2"),
        ("sz", "0"),
        ("side", "sell"),
        ("reduceOnly", 1),
        ("isTrigger", True),
        ("children", [{}]),
        ("cloid", "invalid"),
        ("extra", 1),
        ("timestamp", 253402300799999),
    ],
)
def test_rejects_invalid_or_unmodeled_open_orders(responses: dict[str, object], field: str, value: object) -> None:
    invalid = open_order()
    invalid[field] = value
    responses["frontendOpenOrders"] = [invalid]
    with pytest.raises(AccountSnapshotError):
        load_account_snapshot(network="testnet", account_address=ADDRESS, baseline=baseline)


def test_rejects_duplicate_positions(responses: dict[str, object]) -> None:
    cast(dict[str, object], responses["clearinghouseState"])["assetPositions"] = [position(), position()]
    with pytest.raises(AccountSnapshotError, match="Duplicate position"):
        load_account_snapshot(network="testnet", account_address=ADDRESS, baseline=baseline)


def test_rejects_omitted_position_with_nonzero_total(responses: dict[str, object]) -> None:
    cast(dict[str, object], responses["clearinghouseState"])["assetPositions"] = []
    with pytest.raises(AccountSnapshotError, match="position total"):
        load_account_snapshot(network="testnet", account_address=ADDRESS, baseline=baseline)


def test_rejects_duplicate_open_orders(responses: dict[str, object]) -> None:
    responses["frontendOpenOrders"] = [open_order(), open_order()]
    with pytest.raises(AccountSnapshotError, match="duplicate exchange"):
        load_account_snapshot(network="testnet", account_address=ADDRESS, baseline=baseline)


def test_rejects_missing_valuation(responses: dict[str, object]) -> None:
    responses["allMids"] = {"BTC": "100000"}
    with pytest.raises(AccountSnapshotError, match="Missing public valuation"):
        load_account_snapshot(network="testnet", account_address=ADDRESS, baseline=baseline)


def test_rejects_changed_exposure_during_fetch(responses: dict[str, object], monkeypatch: pytest.MonkeyPatch) -> None:
    count = 0

    def post(network: str, payload: dict[str, object]) -> object:
        nonlocal count
        if payload["type"] == "frontendOpenOrders":
            count += 1
            return [] if count == 2 else [open_order()]
        return deepcopy(responses[str(payload["type"])])

    monkeypatch.setattr(module, "_post", post)
    with pytest.raises(AccountSnapshotError, match="exposure changed"):
        load_account_snapshot(network="testnet", account_address=ADDRESS, baseline=baseline)


def test_rejects_account_mode_change(responses: dict[str, object], monkeypatch: pytest.MonkeyPatch) -> None:
    count = 0

    def post(network: str, payload: dict[str, object]) -> object:
        nonlocal count
        if payload["type"] == "userAbstraction":
            count += 1
            return "unifiedAccount" if count == 2 else "disabled"
        return deepcopy(responses[str(payload["type"])])

    monkeypatch.setattr(module, "_post", post)
    with pytest.raises(AccountSnapshotError, match="abstraction changed"):
        load_account_snapshot(network="testnet", account_address=ADDRESS, baseline=baseline)


def test_rejects_slow_account_fetch(responses: dict[str, object], monkeypatch: pytest.MonkeyPatch) -> None:
    ticks = iter((10.0, 16.0))
    monkeypatch.setattr(time, "monotonic", lambda: next(ticks))
    with pytest.raises(AccountSnapshotError, match="exceeded 5 seconds"):
        load_account_snapshot(network="testnet", account_address=ADDRESS, baseline=baseline)


@pytest.mark.parametrize("change", ["day", "account", "network", "coverage", "opening"])
def test_daily_baseline_cannot_be_missing_or_wrong(responses: dict[str, object], change: str) -> None:
    def invalid(at: datetime) -> DailyBaseline:
        correct = baseline(at)
        if change == "day":
            return replace(correct, day=(at - timedelta(days=1)).date())
        if change == "account":
            return replace(correct, account_address="0x" + "1" * 40)
        if change == "network":
            return replace(correct, network="mainnet")
        if change == "coverage":
            return replace(correct, transfers_through=at - timedelta(seconds=1))
        return replace(correct, opening_equity=Decimal("NaN"))

    with pytest.raises(AccountSnapshotError):
        load_account_snapshot(network="testnet", account_address=ADDRESS, baseline=invalid)


def test_loads_all_exposure_and_transfer_adjusted_loss(responses: dict[str, object]) -> None:
    result = load_account_snapshot(
        network="testnet",
        account_address=ADDRESS,
        baseline=lambda at: replace(baseline(at), net_transfers=Decimal("50")),
    )
    assert result.account.daily_pnl == Decimal("-150")
    assert result.account.positions == {"BTC": Decimal("0.01")}
    assert result.account.marks == {"BTC": Decimal("100010"), "ETH": Decimal("2100")}
    assert result.account.open_orders[0].quantity == Decimal("0.5")
    assert result.account.open_orders[0].side == "sell"
    result.check(network="testnet", address=ADDRESS, now=datetime.now(UTC), maximum_age=10)


def test_zero_midnight_equity_allows_verified_first_deposit(responses: dict[str, object]) -> None:
    result = load_account_snapshot(
        network="testnet",
        account_address=ADDRESS,
        baseline=lambda at: replace(baseline(at), opening_equity=Decimal(0), net_transfers=Decimal("10000")),
    )
    assert result.account.daily_pnl == Decimal("-100")


@pytest.mark.parametrize("offset,elapsed", [(1.0, 0.0), (0.0, 11.0), (0.0, -1.0)])
def test_clock_rejects_jump_staleness_or_reversed_monotonic(offset: float, elapsed: float) -> None:
    now = datetime.now(UTC)
    tick = time.monotonic()
    evidence = ClockEvidence(now, now, tick)
    with pytest.raises(AccountSnapshotError, match="Clock evidence"):
        evidence.check(now=now + timedelta(seconds=elapsed + offset), monotonic_now=tick + elapsed, maximum_age=10)


def test_clock_rejects_exchange_skew() -> None:
    now = datetime.now(UTC)
    evidence = ClockEvidence(now - timedelta(seconds=3), now, 1)
    with pytest.raises(AccountSnapshotError, match="Exchange clock"):
        evidence.check(now=now, monotonic_now=1, maximum_age=10)


@pytest.mark.parametrize(
    "network,address", [("other", ADDRESS), ("testnet", "bad-address"), (None, ADDRESS), ("testnet", None)]
)
def test_invalid_binding_rejected_before_request(network: str, address: str, monkeypatch: pytest.MonkeyPatch) -> None:
    def never_post(*args: object) -> object:
        pytest.fail("Invalid binding must not reach network")

    monkeypatch.setattr(module, "_post", never_post)
    with pytest.raises(AccountSnapshotError, match="trading account"):
        load_account_snapshot(network=network, account_address=address, baseline=baseline)


def test_baseline_wrong_return_type_is_rejected(responses: dict[str, object]) -> None:
    def invalid(at: datetime) -> DailyBaseline:
        return cast(DailyBaseline, None)

    with pytest.raises(AccountSnapshotError, match="must return a DailyBaseline"):
        load_account_snapshot(network="testnet", account_address=ADDRESS, baseline=invalid)


def test_network_exception_is_sanitized(responses: dict[str, object], monkeypatch: pytest.MonkeyPatch) -> None:
    def fail(*args: object) -> object:
        raise OSError("sensitive upstream detail")

    monkeypatch.setattr(module, "_post", fail)
    with pytest.raises(AccountSnapshotError, match="Public account request failed") as error:
        load_account_snapshot(network="testnet", account_address=ADDRESS, baseline=baseline)
    assert "sensitive" not in str(error.value)
