from __future__ import annotations

from copy import deepcopy
from decimal import Decimal

import pytest

from quant.whale_analysis import analyze_fills


def fill(stamp: int, start: str, size: str, side: str, pnl: str = "0", *, coin: str = "BTC") -> dict[str, object]:
    position, quantity = Decimal(start), Decimal(size)
    if side == "B":
        direction = "Open Long" if position >= 0 else "Close Short" if quantity <= -position else "Short > Long"
    else:
        direction = "Open Short" if position <= 0 else "Close Long" if quantity <= position else "Long > Short"
    return {
        "coin": coin,
        "px": "100",
        "sz": size,
        "side": side,
        "time": stamp,
        "startPosition": start,
        "dir": direction,
        "closedPnl": pnl,
        "hash": "0x" + "a" * 64,
        "oid": stamp,
        "crossed": False,
        "fee": "0.1",
        "tid": stamp,
        "feeToken": "USDC",
    }


def test_complete_losing_episode_is_retained_in_expectancy() -> None:
    result = analyze_fills([fill(10, "0", "1", "B"), fill(30, "1", "1", "A", "-2")], [], start_ms=0, end_ms=100)
    stats = result["episode_statistics"]
    assert isinstance(stats, dict)
    assert stats["count"] == 1
    assert stats["mean_observed_net_pnl_usdc"] == "-2.2"
    assert stats["win_rate_pct"] == "0"


def funding(stamp: int, amount: str, position: str = "1", *, coin: str = "BTC") -> dict[str, object]:
    return {
        "time": stamp,
        "hash": "0x" + "b" * 64,
        "delta": {
            "coin": coin,
            "fundingRate": "0.001",
            "szi": position,
            "type": "funding",
            "usdc": amount,
            "nSamples": None,
        },
    }


def analyze(rows: list[object], events: list[object] | None = None) -> dict[str, object]:
    return analyze_fills(rows, [] if events is None else events, start_ms=0, end_ms=100)


def test_positive_observed_expectancy_can_include_losing_episodes() -> None:
    result = analyze(
        [fill(10, "0", "1", "B"), fill(20, "1", "1", "A", "4"), fill(30, "0", "1", "A"), fill(40, "-1", "1", "B", "-1")]
    )
    stats = result["episode_statistics"]
    assert isinstance(stats, dict)
    assert (stats["count"], stats["wins"], stats["losses"], stats["win_rate_pct"]) == (2, 1, 1, "50.0")
    assert stats["mean_observed_net_pnl_usdc"] == "1.3"
    assert stats["average_net_win_usdc"] == "3.8"
    assert stats["average_net_loss_usdc"] == "-1.2"
    assert result["live_eligible"] is result["wallet_profit_verified"] is False


def test_fee_rebates_and_funding_receipts_keep_their_signs() -> None:
    opening, closing = fill(10, "0", "1", "B"), fill(30, "1", "1", "A")
    opening["fee"], closing["fee"] = "-0.1", "0.2"
    result = analyze([opening, closing], [funding(20, "0.05")])
    totals = result["global"]
    assert isinstance(totals, dict)
    assert totals["reported_fee_usdc"] == "0.1"
    assert totals["observed_funding_usdc"] == "0.05"
    assert totals["reported_fee_net_realized_plus_funding_usdc"] == "-0.05"
    stats = result["episode_statistics"]
    assert isinstance(stats, dict) and stats["mean_observed_net_pnl_usdc"] == "-0.05"


def test_partial_additions_and_reductions_form_one_position_episode() -> None:
    result = analyze(
        [
            fill(10, "0", "1", "B"),
            fill(15, "1", "1", "B"),
            fill(25, "2", ".5", "A", ".5"),
            fill(35, "1.5", "1.5", "A", "2"),
        ],
        [funding(20, "-.3", "2")],
    )
    episodes = result["episodes"]
    assert isinstance(episodes, list) and len(episodes) == 1
    assert episodes[0]["actions"] == {"open": 1, "add": 1, "reduce": 1, "close": 1}
    assert episodes[0]["reported_fee_net_realized_plus_funding_usdc"] == "1.8"
    assert episodes[0]["holding_ms"] == 25


def test_maker_taker_activity_is_separate_from_position_exposure() -> None:
    closing = fill(30, "2", "2", "A", "1")
    closing["crossed"] = True
    result = analyze([closing, fill(10, "0", "2", "B")])
    totals = result["global"]
    assert isinstance(totals, dict)
    assert (totals["maker_shares"], totals["taker_shares"]) == ("2", "2")
    assert (totals["maker_notional_usdc"], totals["taker_notional_usdc"]) == ("200", "200")
    assert totals["maker_notional_fraction"] == "0.5"
    coins = result["per_coin"]
    assert isinstance(coins, dict)
    assert coins["BTC"]["first_observed_start_position"] == coins["BTC"]["last_observed_end_position"] == "0"


@pytest.mark.parametrize(
    "kind", ["left", "right", "gap", "flip", "same_time", "builder", "funding_time", "funding_position"]
)
def test_ambiguous_or_censored_episodes_do_not_produce_win_statistics(kind: str) -> None:
    rows = [fill(10, "0", "1", "B"), fill(30, "1", "1", "A", "2")]
    events: list[object] = []
    if kind == "left":
        rows = rows[1:]
    elif kind == "right":
        rows = rows[:1]
    elif kind == "gap":
        rows[1] = fill(30, "2", "2", "A", "2")
    elif kind == "flip":
        rows = [rows[0], fill(20, "1", "2", "A", "2"), fill(30, "-1", "1", "B", "2")]
    elif kind == "same_time":
        rows[1]["time"] = 10
    elif kind == "builder":
        rows[0]["builderFee"] = "0.01"
    elif kind == "funding_time":
        events = [funding(30, "-.1")]
    else:
        events = [funding(20, "-.1", "2")]
    result = analyze(list(rows), events)
    stats = result["episode_statistics"]
    assert isinstance(stats, dict) and stats["count"] == 0 and stats["win_rate_pct"] is None
    episodes = result["episodes"]
    assert isinstance(episodes, list) and all(episode["exclusion_reasons"] for episode in episodes)


def test_builder_fee_is_separate_and_never_silently_double_counted() -> None:
    opening = fill(10, "0", "1", "B")
    opening["builderFee"] = ".05"
    result = analyze([opening, fill(30, "1", "1", "A", "1")])
    totals = result["global"]
    assert isinstance(totals, dict)
    assert totals["reported_fee_net_realized_plus_funding_usdc"] == "0.8"
    assert totals["net_if_builder_fee_is_additional_usdc"] == "0.75"
    assert totals["reported_builder_fee_usdc"] == "0.05"


def test_excluded_markets_and_fee_currencies_never_enter_USDC_totals() -> None:
    spot = fill(1, "0", "1", "B", "1000", coin="@123")
    spot["dir"] = "Buy"
    slash = {**spot, "coin": "PURR/USDC", "time": 2, "tid": 2}
    other = fill(3, "0", "1", "B", "2000", coin="xyz:GOLD")
    foreign = {**fill(4, "0", "1", "B", "3000", coin="ETH"), "feeToken": "USDT"}
    result = analyze(
        [spot, slash, other, foreign, fill(10, "0", "1", "B")],
        [funding(20, "1000", coin="xyz:GOLD"), funding(21, "-.1")],
    )
    totals = result["global"]
    excluded = result["excluded"]
    assert isinstance(totals, dict) and totals["reported_closed_pnl_usdc"] == "0"
    assert totals["observed_funding_usdc"] == "-0.1"
    assert isinstance(excluded, dict)
    assert [row["reason"] for row in excluded["fills"]] == ["spot", "spot", "other_dex", "non_USDC_fee_token"]
    assert len(excluded["funding"]) == 1


@pytest.mark.parametrize("coin", ["@334", "TOKEN/USDC"])
def test_known_spot_dust_conversion_is_excluded_without_losing_perpetual_activity(coin: str) -> None:
    dust = {
        "coin": coin,
        "px": "0.1315",
        "sz": "0.00170416",
        "side": "A",
        "time": 20,
        "startPosition": "0.00170416",
        "dir": "Spot Dust Conversion",
        "closedPnl": "0.0",
        "hash": "0x" + "0" * 64,
        "oid": 520294979705,
        "crossed": True,
        "fee": "0.0",
        "tid": 0,
        "feeToken": "USDC",
        "twapId": None,
    }
    result = analyze([fill(10, "0", "1", "B"), dust, fill(30, "1", "1", "A", "2")])
    totals, excluded = result["global"], result["excluded"]
    assert isinstance(totals, dict) and totals["fill_count"] == 2
    assert totals["reported_fee_net_realized_plus_funding_usdc"] == "1.8"
    assert isinstance(excluded, dict) and excluded["fills"][0]["reason"] == "spot"


@pytest.mark.parametrize("fee_token", ["USDC", "USDT"])
def test_spot_dust_direction_on_native_coin_is_rejected_even_with_unsupported_fee_token(fee_token: str) -> None:
    row = {**fill(20, "1", "1", "A"), "dir": "Spot Dust Conversion", "feeToken": fee_token}
    with pytest.raises(ValueError, match="direction|spot"):
        analyze([row])


def test_excluded_same_coin_activity_invalidates_apparent_complete_episode() -> None:
    unknown = {**fill(20, "1", "1", "B"), "feeToken": "OTHER"}
    result = analyze([fill(10, "0", "1", "B"), unknown, fill(30, "1", "1", "A", "1")])
    episodes = result["episodes"]
    assert isinstance(episodes, list) and "unsupported_fill_inside_episode" in episodes[0]["exclusion_reasons"]


def test_fresh_flat_anchor_after_gap_can_start_new_complete_episode() -> None:
    result = analyze([fill(5, "0", "2", "B"), fill(10, "0", "1", "B"), fill(30, "1", "1", "A", "1")])
    stats = result["episode_statistics"]
    assert isinstance(stats, dict) and stats["count"] == 1


@pytest.mark.parametrize("position,side,expected", [("1", "A", "long"), ("-1", "B", "short")])
def test_censored_closing_fill_retains_held_direction(position: str, side: str, expected: str) -> None:
    result = analyze([fill(30, position, "1", side, "2")])
    episodes = result["episodes"]
    assert isinstance(episodes, list) and episodes[0]["side"] == expected


@pytest.mark.parametrize(
    "field,value",
    [
        ("px", "NaN"),
        ("sz", "0"),
        ("fee", float("nan")),
        ("time", 101),
        ("time", -1),
        ("time", True),
        ("crossed", 1),
        ("side", "BUY"),
        ("tid", True),
        ("oid", -1),
        ("hash", "invalid"),
        ("dir", "Alien"),
        ("dir", "Close Short"),
        ("builderFee", "-1"),
        ("startPosition", "1e10000"),
        ("closedPnl", "1"),
        ("twapId", -1),
    ],
)
def test_rejects_malformed_fill_values(field: str, value: object) -> None:
    row = fill(10, "0", "1", "B")
    row[field] = value
    with pytest.raises(ValueError):
        analyze([row])


@pytest.mark.parametrize(
    "kind",
    [
        "unknown",
        "missing",
        "duplicate",
        "fund_duplicate",
        "fund_nonfinite",
        "fund_unknown",
        "fund_future",
        "liquidation_unknown",
    ],
)
def test_strict_record_schema_and_duplicate_detection(kind: str) -> None:
    rows: list[object] = [fill(10, "0", "1", "B")]
    events: list[object] = [funding(20, "-.1")]
    if kind == "unknown":
        rows = [{**fill(10, "0", "1", "B"), "typo": 1}]
    elif kind == "missing":
        row = fill(10, "0", "1", "B")
        del row["fee"]
        rows = [row]
    elif kind == "duplicate":
        rows *= 2
    elif kind == "fund_duplicate":
        events *= 2
    elif kind == "fund_future":
        events = [funding(101, "0")]
    elif kind == "liquidation_unknown":
        rows = [{**fill(10, "0", "1", "B"), "liquidation": {"unknown": 1}}]
    else:
        event = funding(20, "Infinity" if kind == "fund_nonfinite" else "0")
        if kind == "fund_unknown":
            event["unknown"] = 1
        events = [event]
    with pytest.raises(ValueError):
        analyze(rows, events)


def test_empty_history_has_no_win_rate_or_profitability_claim() -> None:
    result = analyze([])
    stats = result["episode_statistics"]
    assert isinstance(stats, dict) and stats["count"] == 0 and stats["mean_observed_net_pnl_usdc"] is None
    assert result["coverage_verified"] is False


def test_funding_without_fills_is_kept_but_never_fabricates_an_episode() -> None:
    result = analyze([], [funding(20, ".3", coin="ETH")])
    assert result["episodes"] == []
    totals = result["global"]
    assert isinstance(totals, dict) and totals["observed_funding_usdc"] == "0.3"


def test_observed_fill_and_funding_extents_remain_separate() -> None:
    result = analyze(
        [fill(10, "0", "1", "B"), fill(30, "1", "1", "A", "2")],
        [funding(1, ".1"), funding(20, ".1"), funding(90, ".1")],
    )
    totals = result["global"]
    assert isinstance(totals, dict)
    assert (totals["first_fill_ms"], totals["last_fill_ms"]) == (10, 30)
    assert (totals["first_funding_ms"], totals["last_funding_ms"]) == (1, 90)
    assert totals["cash_component_coverage_verified"] is False


def test_analysis_is_deterministic_and_does_not_mutate_inputs() -> None:
    rows = [fill(30, "1", "1", "A", "2"), fill(10, "0", "1", "B")]
    saved = deepcopy(rows)
    assert analyze(list(rows)) == analyze(list(reversed(rows)))
    assert rows == saved


def test_inclusive_exchange_end_boundary_preserves_last_fill_and_funding() -> None:
    result = analyze([fill(10, "0", "1", "B"), fill(100, "1", "1", "A", "2")], [funding(100, ".1")])
    totals = result["global"]
    assert isinstance(totals, dict) and totals["fill_count"] == 2 and totals["funding_count"] == 1


@pytest.mark.parametrize(
    "fills,fundings,start,end",
    [
        (None, [], 0, 100),
        ([], None, 0, 100),
        ([{}] * 2001, [], 0, 100),
        ([], [{}] * 501, 0, 100),
        ([], [], True, 100),
        ([], [], 100, 100),
    ],
)
def test_input_shapes_windows_and_hard_caps(fills: object, fundings: object, start: int, end: int) -> None:
    with pytest.raises(ValueError):
        analyze_fills(fills, fundings, start_ms=start, end_ms=end)
