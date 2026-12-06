"""Generated coverage for venue-qualified public account snapshots."""

from copy import deepcopy
from datetime import UTC, datetime, timedelta
from decimal import Decimal
from importlib import import_module
from pathlib import Path
from string import ascii_uppercase, digits

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"


@pytest.mark.parametrize(("venue", "dex", "other_venue"), [("default", "", "xyz"), ("xyz", "xyz", "default")])
@pytest.mark.parametrize("matching_baseline", [True, False])
@settings(derandomize=True, database=None, max_examples=24, deadline=None)
@given(
    symbols=st.lists(
        st.from_regex(f"[{ascii_uppercase}][{ascii_uppercase}{digits}_-]{{0,31}}", fullmatch=True),
        min_size=2,
        max_size=5,
        unique=True,
    ),
    short=st.booleans(),
    transfers=st.integers(min_value=-500, max_value=500),
    network=st.sampled_from(("testnet", "mainnet")),
)
def test_snapshot_binds_every_read_and_daily_baseline_to_selected_venue(
    venue: str,
    dex: str,
    other_venue: str,
    matching_baseline: bool,
    symbols: list[str],
    short: bool,
    transfers: int,
    network: str,
) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        account = import_module("quant.account")

    address = "0x" + "0" * 40
    prefix = f"{dex}:" if dex else ""
    *position_coins, order_coin = [prefix + symbol for symbol in symbols]
    size = Decimal("-0.01" if short else "0.01")
    positions = [
        {
            "type": "oneWay",
            "position": {
                "coin": coin,
                "szi": str(size),
                "positionValue": "1000",
                "entryPx": "100000",
                "cumFunding": dict.fromkeys(("allTime", "sinceChange", "sinceOpen"), "0"),
                "leverage": {"type": "cross", "value": 2},
                "liquidationPx": None,
                "marginUsed": "500",
                "maxLeverage": 50,
                "returnOnEquity": "0",
                "unrealizedPnl": "0",
            },
        }
        for coin in position_coins
    ]

    now = datetime.now(UTC)
    latest_at = now.replace(microsecond=now.microsecond // 1000 * 1000)
    first_at = latest_at - timedelta(milliseconds=100)

    def state(at: datetime) -> dict[str, object]:
        summary = {
            "accountValue": "9900",
            "totalMarginUsed": str(500 * len(positions)),
            "totalNtlPos": str(1000 * len(positions)),
            "totalRawUsd": "9900",
        }
        return {
            "assetPositions": positions,
            "crossMaintenanceMarginUsed": "50",
            "crossMarginSummary": summary,
            "marginSummary": summary,
            "time": int(at.timestamp() * 1000),
            "withdrawable": "9800",
        }

    mids = {coin: "100010" for coin in position_coins} | {order_coin: "2100"}
    expected_reads = [
        {"type": "userAbstraction", "user": address},
        {"type": "clearinghouseState", "user": address, "dex": dex},
        {"type": "frontendOpenOrders", "user": address, "dex": dex},
        {"type": "allMids", "dex": dex},
        {"type": "frontendOpenOrders", "user": address, "dex": dex},
        {"type": "clearinghouseState", "user": address, "dex": dex},
        {"type": "userAbstraction", "user": address},
    ]
    orders = [
        {
            "coin": order_coin,
            "isPositionTpsl": False,
            "isTrigger": False,
            "limitPx": "2000",
            "oid": 5,
            "orderType": "Limit",
            "origSz": "1",
            "reduceOnly": False,
            "side": "A",
            "sz": "0.5",
            "timestamp": 1,
            "triggerCondition": "N/A",
            "triggerPx": "0",
        }
    ]
    responses = ["disabled", state(first_at), orders, mids, orders, state(latest_at), "disabled"]
    reads: list[tuple[str, dict[str, object]]] = []
    baseline_times: list[datetime] = []

    def post(request_network: str, payload: dict[str, object]) -> object:
        reads.append((request_network, payload.copy()))
        return deepcopy(responses[len(reads) - 1])

    opening = Decimal("10000")

    def baseline(at: datetime) -> object:
        baseline_times.append(at)
        return account.DailyBaseline(
            network,
            address,
            latest_at.date(),
            opening,
            Decimal(transfers),
            latest_at,
            venue=account.Venue(venue if matching_baseline else other_venue),
        )

    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(account, "_post", post)
        if matching_baseline:
            snapshot = account.load_account_snapshot(
                network=network, account_address=address, venue=venue, baseline=baseline
            )
            assert snapshot.venue.value == venue
            assert snapshot.account.positions == dict.fromkeys(position_coins, size)
            assert [order.coin for order in snapshot.account.open_orders] == [order_coin]
            assert snapshot.account.marks == {coin: Decimal(mid) for coin, mid in mids.items()}
            assert snapshot.opening_equity == opening
            assert snapshot.account.daily_pnl == Decimal("9900") - opening - transfers
        else:
            with pytest.raises(account.AccountSnapshotError, match="Daily baseline venue binding mismatch"):
                account.load_account_snapshot(network=network, account_address=address, venue=venue, baseline=baseline)

    assert reads == [(network, payload) for payload in expected_reads]
    assert baseline_times == [latest_at]
