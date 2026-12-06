"""Regression coverage for venue-qualified archived account snapshots."""

from copy import deepcopy
from datetime import UTC, datetime
from decimal import Decimal
from importlib import import_module
from pathlib import Path
from string import ascii_uppercase

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"
ADDRESS = "0x" + "0" * 40


@settings(derandomize=True, database=None, max_examples=24)
@given(symbol=st.text(alphabet=ascii_uppercase, min_size=1, max_size=8))
def test_public_snapshot_keeps_qualified_symbols_on_selected_dex(symbol: str) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        account = import_module("quant.account")

        coin = f"xyz:{symbol}"
        now = datetime.now(UTC)
        margin = {"accountValue": "9900", "totalMarginUsed": "100", "totalNtlPos": "1000", "totalRawUsd": "9900"}
        responses = {
            "userAbstraction": "disabled",
            "clearinghouseState": {
                "assetPositions": [
                    {
                        "type": "oneWay",
                        "position": {
                            "coin": coin,
                            "szi": "0.01",
                            "positionValue": "1000",
                            "entryPx": "100000",
                            "cumFunding": {"allTime": "0", "sinceChange": "0", "sinceOpen": "0"},
                            "leverage": {"type": "cross", "value": 2},
                            "liquidationPx": None,
                            "marginUsed": "500",
                            "maxLeverage": 50,
                            "returnOnEquity": "0",
                            "unrealizedPnl": "0",
                        },
                    }
                ],
                "crossMaintenanceMarginUsed": "50",
                "crossMarginSummary": margin.copy(),
                "marginSummary": margin,
                "time": int(now.timestamp() * 1000),
                "withdrawable": "9800",
            },
            "frontendOpenOrders": [],
            "allMids": {coin: "100010"},
        }
        requests: list[dict[str, object]] = []

        def post(network: str, payload: dict[str, object]) -> object:
            assert network == "testnet"
            requests.append(payload)
            return deepcopy(responses[str(payload["type"])])

        def venue_baseline(at: datetime) -> object:
            return account.DailyBaseline(
                "testnet", ADDRESS, at.date(), Decimal(10_000), Decimal(0), at, account.Venue.XYZ
            )

        patch.setattr(account, "_post", post)
        snapshot = account.load_account_snapshot(
            network="testnet", account_address=ADDRESS, baseline=venue_baseline, venue="xyz"
        )

    assert snapshot.venue is account.Venue.XYZ
    assert snapshot.account.positions == {coin: Decimal("0.01")}
    assert snapshot.account.marks == {coin: Decimal("100010")}
    routed_requests = [request for request in requests if request["type"] != "userAbstraction"]
    assert {request["type"] for request in routed_requests} == {"clearinghouseState", "frontendOpenOrders", "allMids"}
    assert all(request["dex"] == "xyz" for request in routed_requests)
