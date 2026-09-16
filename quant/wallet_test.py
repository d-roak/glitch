from __future__ import annotations

import time
from copy import deepcopy

import pytest

from quant import wallet

ADDRESS = "0x" + "1" * 40


def fill() -> dict[str, object]:
    return {
        "coin": "BTC",
        "px": "100",
        "sz": "1",
        "side": "B",
        "time": 100,
        "startPosition": "0",
        "dir": "Open Long",
        "closedPnl": "2",
        "hash": "abc",
        "oid": 1,
        "crossed": True,
        "fee": "0.15",
        "builderFee": "0.05",
        "tid": 2,
        "feeToken": "USDC",
    }


def funding() -> dict[str, object]:
    return {
        "time": 101,
        "hash": "def",
        "delta": {
            "coin": "BTC",
            "fundingRate": "0.0001",
            "szi": "1",
            "type": "funding",
            "usdc": "-0.1",
            "nSamples": None,
        },
    }


def responses(monkeypatch: pytest.MonkeyPatch, fills: object, fundings: object) -> None:
    def post(network: str, payload: dict[str, object]) -> object:
        assert network == "mainnet"
        assert payload["user"] == ADDRESS
        return deepcopy(fills if payload["type"] == "userFillsByTime" else fundings)

    monkeypatch.setattr(wallet, "_post", post)


def test_costs_do_not_double_count_builder_fee_and_keep_funding_sign(monkeypatch: pytest.MonkeyPatch) -> None:
    responses(monkeypatch, [fill()], [funding()])
    report = wallet.observed_costs("mainnet", ADDRESS, 0, 200)
    assert report["fee_usdc"] == "0.15"
    assert report["funding_usdc"] == "-0.1"
    assert report["net_realized_after_fees_and_funding_usdc"] == "1.75"
    assert report["taker_fill_count"] == 1
    assert report["coverage_verified"] is False
    assert report["slippage_measured"] is False


def test_rebates_and_positive_funding_are_income(monkeypatch: pytest.MonkeyPatch) -> None:
    row = fill() | {"fee": "-0.01", "crossed": False}
    credit = funding() | {
        "delta": {"coin": "BTC", "fundingRate": "-0.0001", "szi": "1", "type": "funding", "usdc": "0.2"}
    }
    responses(monkeypatch, [row], [credit])
    report = wallet.observed_costs("mainnet", ADDRESS, 0, 200)
    assert report["net_realized_after_fees_and_funding_usdc"] == "2.21"
    assert report["maker_fill_count"] == 1


def test_no_fills_does_not_claim_measured_costs(monkeypatch: pytest.MonkeyPatch) -> None:
    responses(monkeypatch, [], [])
    assert wallet.observed_costs("mainnet", ADDRESS, 0, 200)["actual_costs_measured"] is False


@pytest.mark.parametrize("coin", ["kPEPE", "kSHIB", "kBONK"])
def test_costs_accept_mixed_case_native_fills_and_funding(monkeypatch: pytest.MonkeyPatch, coin: str) -> None:
    credit = funding() | {
        "delta": {"coin": coin, "fundingRate": "-0.0001", "szi": "1", "type": "funding", "usdc": "0.2"}
    }
    responses(monkeypatch, [fill() | {"coin": coin}], [credit])
    assert wallet.observed_costs("mainnet", ADDRESS, 0, 200)["net_realized_after_fees_and_funding_usdc"] == "2.05"


@pytest.mark.parametrize(
    "change",
    [
        {"coin": "@1"},
        {"coin": "xyz:BTC"},
        {"feeToken": "BTC"},
        {"fee": "NaN"},
        {"px": "0"},
        {"sz": "-1"},
        {"crossed": 1},
        {"side": "BUY"},
        {"tid": True},
        {"typo": "bad"},
        {"time": 200},
    ],
)
def test_rejects_malformed_fills(monkeypatch: pytest.MonkeyPatch, change: dict[str, object]) -> None:
    responses(monkeypatch, [fill() | change], [])
    with pytest.raises(ValueError):
        wallet.observed_costs("mainnet", ADDRESS, 0, 200)


def test_rejects_duplicate_fills(monkeypatch: pytest.MonkeyPatch) -> None:
    responses(monkeypatch, [fill(), fill()], [])
    with pytest.raises(ValueError, match="Duplicate fill"):
        wallet.observed_costs("mainnet", ADDRESS, 0, 200)


def test_rejects_duplicate_funding(monkeypatch: pytest.MonkeyPatch) -> None:
    responses(monkeypatch, [], [funding(), funding()])
    with pytest.raises(ValueError, match="Duplicate funding"):
        wallet.observed_costs("mainnet", ADDRESS, 0, 200)


def test_rejects_nonfunding_delta(monkeypatch: pytest.MonkeyPatch) -> None:
    row = funding() | {"delta": {"coin": "BTC", "fundingRate": "0", "szi": "1", "type": "deposit", "usdc": "1"}}
    responses(monkeypatch, [], [row])
    with pytest.raises(ValueError, match="funding ledger"):
        wallet.observed_costs("mainnet", ADDRESS, 0, 200)


@pytest.mark.parametrize("network,address", [("wrong", ADDRESS), ("mainnet", "secret"), ("mainnet", "0x123")])
def test_rejects_bad_identity_before_network(monkeypatch: pytest.MonkeyPatch, network: str, address: str) -> None:
    def post(network: str, payload: dict[str, object]) -> object:
        raise AssertionError("network must not be called")

    monkeypatch.setattr(wallet, "_post", post)
    with pytest.raises(ValueError):
        wallet.wallet_status(network, address)


def test_splits_saturated_fills_without_overlapping_boundaries(monkeypatch: pytest.MonkeyPatch) -> None:
    calls: list[tuple[int, int]] = []

    def post(network: str, payload: dict[str, object]) -> object:
        if payload["type"] == "userFunding":
            return []
        left, right = payload["startTime"], payload["endTime"]
        assert isinstance(left, int) and isinstance(right, int)
        calls.append((left, right))
        if (left, right) == (0, 199):
            return [fill()] * 2000
        return [fill() | {"time": left, "tid": left}]

    monkeypatch.setattr(wallet, "_post", post)
    assert wallet.observed_costs("mainnet", ADDRESS, 0, 200)["fill_count"] == 2
    assert calls == [(0, 199), (0, 99), (100, 199)]


def test_rejects_single_timestamp_saturation(monkeypatch: pytest.MonkeyPatch) -> None:
    responses(monkeypatch, [fill()] * 2000, [])
    with pytest.raises(ValueError, match="Ambiguous saturated"):
        wallet.observed_costs("mainnet", ADDRESS, 100, 101)


def test_splits_saturated_funding(monkeypatch: pytest.MonkeyPatch) -> None:
    def post(network: str, payload: dict[str, object]) -> object:
        if payload["type"] == "userFillsByTime":
            return []
        left, right = payload["startTime"], payload["endTime"]
        assert isinstance(left, int)
        if (left, right) == (0, 199):
            return [funding()] * 500
        return [funding() | {"time": left}]

    monkeypatch.setattr(wallet, "_post", post)
    assert wallet.observed_costs("mainnet", ADDRESS, 0, 200)["funding_count"] == 2


def test_pagination_has_fixed_request_budget(monkeypatch: pytest.MonkeyPatch) -> None:
    count = 0

    def post(network: str, payload: dict[str, object]) -> object:
        nonlocal count
        count += 1
        return [fill() | {"time": payload["startTime"]}] * 2000

    monkeypatch.setattr(wallet, "_post", post)
    # A huge artificial historical clock keeps the depth above the request budget.
    monkeypatch.setattr(time, "time_ns", lambda: 2**200 * 1_000_000)
    with pytest.raises(ValueError, match="128 requests"):
        wallet.observed_costs("mainnet", ADDRESS, 0, 2**199)
    assert count == 128


@pytest.mark.parametrize("start,end", [(0, 0), (2, 1), (True, 2), (-1, 2), (0, 2**100)])
def test_rejects_invalid_cost_window(start: int, end: int) -> None:
    with pytest.raises(ValueError):
        wallet.observed_costs("mainnet", ADDRESS, start, end)


@pytest.mark.parametrize("bad", [{}, "error", ["error"]])
def test_rejects_malformed_history_envelope(monkeypatch: pytest.MonkeyPatch, bad: object) -> None:
    responses(monkeypatch, bad, [])
    with pytest.raises(ValueError):
        wallet.observed_costs("mainnet", ADDRESS, 0, 200)


def test_wallet_status_reports_account_specific_fee_rates(monkeypatch: pytest.MonkeyPatch) -> None:
    replies: dict[str, object] = {
        "clearinghouseState": {
            "marginSummary": {"accountValue": "123", "totalMarginUsed": "1", "totalNtlPos": "10", "totalRawUsd": "122"},
            "withdrawable": "122",
        },
        "spotClearinghouseState": {"balances": [{"coin": "USDC", "token": 0, "total": "5", "hold": "1"}]},
        "userAbstraction": "unifiedAccount",
        "userFees": {"userAddRate": "0.0001", "userCrossRate": "0.0003"},
        "frontendOpenOrders": [{"coin": "BTC", "oid": 1}],
    }

    def post(network: str, payload: dict[str, object]) -> object:
        kind = payload["type"]
        assert isinstance(kind, str)
        return replies[kind]

    monkeypatch.setattr(wallet, "_post", post)
    report = wallet.wallet_status("mainnet", ADDRESS)
    assert report["account_value_usdc"] == "123"
    assert report["maker_fee_rate"] == "0.0001"
    assert report["open_order_count"] == 1
    replies["userAbstraction"] = "unknown"
    with pytest.raises(ValueError, match="abstraction"):
        wallet.wallet_status("mainnet", ADDRESS)
