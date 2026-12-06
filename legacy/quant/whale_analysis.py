"""Pure, bounded public-fill accounting; observed activity is not wallet profit."""

from __future__ import annotations

import re
from collections import Counter
from dataclasses import dataclass
from decimal import Decimal, InvalidOperation, localcontext
from typing import cast

D = Decimal
FILL_REQUIRED = "coin px sz side time startPosition dir closedPnl hash oid crossed fee tid feeToken"
FILL_OPTIONAL = "builderFee liquidation twapId"


@dataclass(frozen=True)
class Fill:
    coin: str
    time: int
    tid: int
    oid: int
    price: Decimal
    size: Decimal
    start: Decimal
    end: Decimal
    pnl: Decimal
    fee: Decimal
    builder_fee: Decimal
    taker: bool
    action: str


@dataclass(frozen=True)
class Funding:
    coin: str
    time: int
    position: Decimal
    usdc: Decimal


def _record(value: object, required: str, optional: str = "") -> dict[str, object]:
    if not isinstance(value, dict) or not set(required.split()) <= value.keys():
        raise ValueError(f"Expected record containing {required}")
    if set(value) - set(required.split()) - set(optional.split()):
        raise ValueError(f"Allowed fields: {required} {optional}")
    return cast(dict[str, object], value)


def _decimal(value: object, name: str) -> Decimal:
    if not isinstance(value, str) or len(value) > 64:
        raise ValueError(f"{name} must be a bounded decimal string")
    try:
        result = D(value)
    except InvalidOperation as error:
        raise ValueError(f"{name} must be a finite decimal string") from error
    if not result.is_finite() or len(result.as_tuple().digits) > 24 or abs(result.adjusted()) > 18:
        raise ValueError(f"{name} has nonfinite or unsupported precision/magnitude")
    return result


def _integer(value: object, name: str) -> int:
    if type(value) is not int or not 0 <= value < 2**63:
        raise ValueError(f"{name} must be a bounded nonnegative integer")
    return value


def _text(value: object, name: str, pattern: str) -> str:
    if not isinstance(value, str) or re.fullmatch(pattern, value) is None:
        raise ValueError(f"Invalid {name}")
    return value


def _time(value: object, start: int, end: int) -> int:
    stamp = _integer(value, "time")
    if not start <= stamp <= end:
        raise ValueError("Record timestamp is outside the declared inclusive [start_ms, end_ms] window")
    return stamp


def _excluded(coin: str, direction: str = "", fee_token: str = "USDC") -> str | None:
    if coin.startswith("@") or "/" in coin or direction in ("Buy", "Sell"):
        return "spot"
    if ":" in coin:
        return "other_dex"
    if fee_token != "USDC":
        return "non_USDC_fee_token"
    return None


def _parse_fill(raw: object, start: int, end: int) -> tuple[Fill, str | None, str]:
    row = _record(raw, FILL_REQUIRED, FILL_OPTIONAL)
    coin = _text(row["coin"], "coin", r"[A-Za-z0-9@][A-Za-z0-9@._:/-]{0,79}")
    fee_token = _text(row["feeToken"], "feeToken", r"[A-Za-z0-9][A-Za-z0-9._-]{0,31}")
    direction = _text(row["dir"], "dir", r"[A-Za-z >]{1,40}")
    if direction not in {
        "Open Long",
        "Open Short",
        "Close Long",
        "Close Short",
        "Long > Short",
        "Short > Long",
        "Liquidated Long",
        "Liquidated Short",
        "Buy",
        "Sell",
        "Spot Dust Conversion",
    }:
        raise ValueError("Unknown fill direction")
    if direction == "Spot Dust Conversion" and not (coin.startswith("@") or "/" in coin):
        raise ValueError("Spot Dust Conversion direction requires an explicitly identified spot market")
    _text(row["hash"], "hash", r"0x[0-9a-fA-F]{64}")
    if row["side"] not in ("A", "B") or type(row["crossed"]) is not bool:
        raise ValueError("Expected fill side A/B and boolean crossed")
    price, size = _decimal(row["px"], "px"), _decimal(row["sz"], "sz")
    if min(price, size) <= 0:
        raise ValueError("Fill price and size must be positive")
    position = _decimal(row["startPosition"], "startPosition")
    final = position + (size if row["side"] == "B" else -size)
    action = (
        "open"
        if position == 0
        else "close"
        if final == 0
        else "flip"
        if position * final < 0
        else "add"
        if abs(final) > abs(position)
        else "reduce"
    )
    reason = _excluded(coin, direction, fee_token)
    if reason is None:
        _text(coin, "native coin", r"[A-Za-z0-9][A-Za-z0-9._-]{0,31}")
        expected = (
            ("Long > Short" if position > 0 else "Short > Long")
            if action == "flip"
            else (
                ("Open Long" if final > 0 else "Open Short")
                if action in ("open", "add")
                else ("Close Long" if position > 0 else "Close Short")
            )
        )
        liquidation_direction = "Liquidated Long" if position > 0 else "Liquidated Short"
        if direction != expected and not (action in ("close", "reduce") and direction == liquidation_direction):
            raise ValueError("Fill direction contradicts signed position transition")
    pnl, fee = _decimal(row["closedPnl"], "closedPnl"), _decimal(row["fee"], "fee")
    if reason is None and action in ("open", "add") and pnl != 0:
        raise ValueError("Opening or adding a position must not report closed PnL")
    builder = _decimal(row["builderFee"], "builderFee") if "builderFee" in row else D(0)
    if builder < 0:
        raise ValueError("builderFee must be nonnegative")
    if row.get("twapId") is not None:
        _integer(row["twapId"], "twapId")
    if row.get("liquidation") is not None:
        liquidation = _record(row["liquidation"], "liquidatedUser markPx method")
        _text(liquidation["liquidatedUser"], "liquidatedUser", r"0x[0-9a-fA-F]{40}")
        if _decimal(liquidation["markPx"], "markPx") <= 0 or liquidation["method"] not in ("market", "backstop"):
            raise ValueError("Expected positive liquidation mark and market/backstop method")
    return (
        Fill(
            coin,
            _time(row["time"], start, end),
            _integer(row["tid"], "tid"),
            _integer(row["oid"], "oid"),
            price,
            size,
            position,
            final,
            pnl,
            fee,
            builder,
            row["crossed"],
            action,
        ),
        reason,
        fee_token,
    )


def _parse_funding(raw: object, start: int, end: int) -> tuple[Funding, str | None]:
    row = _record(raw, "time hash delta")
    _text(row["hash"], "funding hash", r"0x[0-9a-fA-F]{64}")
    delta = _record(row["delta"], "coin fundingRate szi type usdc", "nSamples")
    if delta["type"] != "funding":
        raise ValueError("Expected funding ledger delta")
    coin = _text(delta["coin"], "funding coin", r"[A-Za-z0-9@][A-Za-z0-9@._:/-]{0,79}")
    _decimal(delta["fundingRate"], "fundingRate")
    if delta.get("nSamples") is not None:
        _integer(delta["nSamples"], "nSamples")
    return Funding(
        coin, _time(row["time"], start, end), _decimal(delta["szi"], "szi"), _decimal(delta["usdc"], "usdc")
    ), _excluded(coin)


def _totals(fills: list[Fill], funding: list[Funding]) -> dict[str, object]:
    fee = sum((item.fee for item in fills), D(0))
    builder = sum((item.builder_fee for item in fills), D(0))
    pnl = sum((item.pnl for item in fills), D(0))
    cash = sum((item.usdc for item in funding), D(0))
    shares = sum((item.size for item in fills), D(0))
    notional = sum((item.size * item.price for item in fills), D(0))
    maker_notional = sum((item.size * item.price for item in fills if not item.taker), D(0))
    return {
        "fill_count": len(fills),
        "funding_count": len(funding),
        "first_fill_ms": min((item.time for item in fills), default=None),
        "last_fill_ms": max((item.time for item in fills), default=None),
        "first_funding_ms": min((item.time for item in funding), default=None),
        "last_funding_ms": max((item.time for item in funding), default=None),
        "cash_component_coverage_verified": False,
        "filled_shares": str(shares),
        "filled_notional_usdc": str(notional),
        "maker_fill_count": sum(not item.taker for item in fills),
        "taker_fill_count": sum(item.taker for item in fills),
        "maker_shares": str(sum((item.size for item in fills if not item.taker), D(0))),
        "taker_shares": str(sum((item.size for item in fills if item.taker), D(0))),
        "maker_notional_usdc": str(maker_notional),
        "taker_notional_usdc": str(notional - maker_notional),
        "maker_notional_fraction": str(maker_notional / notional) if notional else None,
        "reported_fee_usdc": str(fee),
        "reported_builder_fee_usdc": str(builder),
        "builder_fee_inclusion": "unknown_not_added_to_reported_fee",
        "reported_closed_pnl_usdc": str(pnl),
        "observed_funding_usdc": str(cash),
        "reported_fee_net_realized_plus_funding_usdc": str(pnl - fee + cash),
        "net_if_builder_fee_is_additional_usdc": str(pnl - fee - builder + cash),
    }


def _episode(
    rows: list[Fill], reasons: set[str], events: list[Funding], ambiguous: set[int], unsupported: set[int]
) -> dict[str, object]:
    first, last = rows[0], rows[-1]
    reasons = set(reasons)
    if first.start != 0:
        reasons.add("left_censored")
    if last.end != 0:
        reasons.add("right_censored")
    if any(row.time in ambiguous for row in rows):
        reasons.add("same_timestamp_fill_order_ambiguous")
    if any(first.time <= stamp <= last.time for stamp in unsupported):
        reasons.add("unsupported_fill_inside_episode")
    if any(row.builder_fee for row in rows):
        reasons.add("builder_fee_inclusion_unknown")
    relevant = [event for event in events if first.time <= event.time <= last.time]
    fill_times = {row.time for row in rows}
    if any(event.time in fill_times for event in relevant):
        reasons.add("funding_fill_timestamp_order_ambiguous")
    allocated = [event for event in relevant if first.time < event.time < last.time and event.time not in fill_times]
    for event in allocated:
        previous = [row for row in rows if row.time < event.time]
        if previous[-1].end != event.position:
            reasons.add("funding_position_mismatch")
    totals = _totals(rows, allocated)
    held = first.start if first.start else first.end
    return {
        "coin": first.coin,
        "start_ms": first.time,
        "end_ms": last.time,
        "start_position": str(first.start),
        "end_position": str(last.end),
        "holding_ms": last.time - first.time,
        "side": "mixed_flip" if any(row.action == "flip" for row in rows) else "long" if held > 0 else "short",
        "eligible_for_episode_statistics": not reasons,
        "exclusion_reasons": sorted(reasons),
        "actions": dict(Counter(row.action for row in rows)),
        **totals,
    }


def _sequences(
    rows: list[Fill], events: list[Funding], unsupported: set[int]
) -> tuple[list[dict[str, object]], list[dict[str, object]]]:
    episodes: list[dict[str, object]] = []
    gaps: list[dict[str, object]] = []
    timestamps = Counter(row.time for row in rows)
    ambiguous = {stamp for stamp, count in timestamps.items() if count > 1}
    current: list[Fill] = []
    reasons: set[str] = set()
    previous: Fill | None = None
    for row in rows:
        if previous is not None and previous.end != row.start:
            gaps.append(
                {
                    "previous_time_ms": previous.time,
                    "next_time_ms": row.time,
                    "expected_position": str(previous.end),
                    "reported_start_position": str(row.start),
                }
            )
            if current:
                episodes.append(_episode(current, reasons | {"sequence_gap"}, events, ambiguous, unsupported))
            current, reasons = [], {"sequence_gap"} if row.start != 0 else set()
        current.append(row)
        if row.action == "flip":
            reasons.add("flip_not_split")
        if row.end == 0:
            episodes.append(_episode(current, reasons, events, ambiguous, unsupported))
            current, reasons = [], set()
        previous = row
    if current:
        episodes.append(_episode(current, reasons, events, ambiguous, unsupported))
    return episodes, gaps


def _statistics(episodes: list[dict[str, object]]) -> dict[str, object]:
    eligible = [episode for episode in episodes if episode["eligible_for_episode_statistics"]]
    pnls = [D(str(episode["reported_fee_net_realized_plus_funding_usdc"])) for episode in eligible]
    wins, losses = [pnl for pnl in pnls if pnl > 0], [pnl for pnl in pnls if pnl < 0]
    return {
        "count": len(pnls),
        "excluded_episode_count": len(episodes) - len(pnls),
        "wins": len(wins),
        "losses": len(losses),
        "flat": sum(pnl == 0 for pnl in pnls),
        "win_rate_pct": str(D(len(wins)) / len(pnls) * 100) if pnls else None,
        "mean_observed_net_pnl_usdc": str(sum(pnls, D(0)) / len(pnls)) if pnls else None,
        "average_net_win_usdc": str(sum(wins, D(0)) / len(wins)) if wins else None,
        "average_net_loss_usdc": str(sum(losses, D(0)) / len(losses)) if losses else None,
        "worst_observed_episode_usdc": str(min(pnls)) if pnls else None,
        "profit_factor": str(sum(wins, D(0)) / -sum(losses, D(0))) if losses else None,
        "observed_net_pnls_usdc": [str(pnl) for pnl in pnls],
        "mean_holding_ms": str(sum((D(str(episode["holding_ms"])) for episode in eligible), D(0)) / len(eligible))
        if eligible
        else None,
        "interpretation": "descriptive_observed_complete_episodes_not_future_expectancy_or_verified_all_cost_PnL",
    }


def analyze_fills(fills: object, funding: object, *, start_ms: int, end_ms: int) -> dict[str, object]:
    """Analyze returned records only; this pure function does not verify API coverage."""
    _integer(start_ms, "start_ms")
    _integer(end_ms, "end_ms")
    if start_ms >= end_ms:
        raise ValueError("Expected an increasing inclusive [start_ms, end_ms] window")
    if not isinstance(fills, list) or len(fills) > 2000 or not isinstance(funding, list) or len(funding) > 500:
        raise ValueError("Expected bounded lists of at most 2000 fills and 500 funding events")
    with localcontext() as context:
        context.prec = 80
        return _analyze(cast(list[object], fills), cast(list[object], funding), start_ms, end_ms)


def _analyze(fills: list[object], funding: list[object], start_ms: int, end_ms: int) -> dict[str, object]:
    accepted, events = [], []
    excluded_fills: list[dict[str, object]] = []
    excluded_funding: list[dict[str, object]] = []
    identities: set[tuple[str, int, int]] = set()
    settlements: set[tuple[str, int]] = set()
    unsupported: dict[str, set[int]] = {}
    fill_times: list[int] = []
    funding_times: list[int] = []
    for raw in fills:
        row, reason, token = _parse_fill(raw, start_ms, end_ms)
        fill_times.append(row.time)
        identity = row.coin, row.tid, row.oid
        if identity in identities:
            raise ValueError("Duplicate fill identity")
        identities.add(identity)
        if reason:
            excluded_fills.append(
                {
                    "coin": row.coin,
                    "time_ms": row.time,
                    "tid": row.tid,
                    "reason": reason,
                    "fee_token": token,
                    "reported_fee": str(row.fee),
                    "reported_closed_pnl": str(row.pnl),
                }
            )
            unsupported.setdefault(row.coin, set()).add(row.time)
        else:
            accepted.append(row)
    for raw in funding:
        event, reason = _parse_funding(raw, start_ms, end_ms)
        funding_times.append(event.time)
        identity_funding = event.coin, event.time
        if identity_funding in settlements:
            raise ValueError("Duplicate funding settlement")
        settlements.add(identity_funding)
        if reason:
            excluded_funding.append(
                {
                    "coin": event.coin,
                    "time_ms": event.time,
                    "reason": reason,
                    "reported_delta_usdc_field": str(event.usdc),
                }
            )
        else:
            events.append(event)
    accepted.sort(key=lambda row: (row.time, row.tid, row.oid))
    events.sort(key=lambda event: (event.time, event.coin))
    coins = sorted({row.coin for row in accepted} | {event.coin for event in events})
    per_coin: dict[str, object] = {}
    all_episodes: list[dict[str, object]] = []
    for coin in coins:
        rows = [row for row in accepted if row.coin == coin]
        coin_events = [event for event in events if event.coin == coin]
        episodes, gaps = _sequences(rows, coin_events, unsupported.get(coin, set()))
        all_episodes.extend(episodes)
        per_coin[coin] = {
            **_totals(rows, coin_events),
            "actions": dict(Counter(row.action for row in rows)),
            "first_observed_start_position": str(rows[0].start) if rows else None,
            "last_observed_end_position": str(rows[-1].end) if rows else None,
            "sequence_gaps": gaps,
            "same_timestamp_fill_groups": sum(count > 1 for count in Counter(row.time for row in rows).values()),
            "episode_statistics": _statistics(episodes),
        }
    global_totals = _totals(accepted, events)
    # Share units differ across assets. Global share sums are activity counts, not portfolio exposure.
    global_totals["share_aggregation_limit"] = "mixed_asset_units_not_account_exposure"
    actions = Counter(row.action for row in accepted)
    diagnostics: list[dict[str, object]] = [
        {
            "label": "inferred_execution_mix",
            "maker_notional_fraction": global_totals["maker_notional_fraction"],
            "remark": "Maker fills do not establish spread capture or latency independence without arrival quotes.",
        },
        {
            "label": "inferred_position_management",
            "adds": actions["add"],
            "reductions": actions["reduce"],
            "flips": actions["flip"],
            "remark": "Observed scaling is not proof of averaging-down, an entry signal, or profitability.",
        },
        {
            "label": "inferred_holding_time",
            "mean_complete_episode_ms": _statistics(all_episodes)["mean_holding_ms"],
            "remark": "Only uncensored unambiguous episodes; observed holding time does not recover an exit rule.",
        },
    ]
    return {
        "schema_version": 1,
        "window": {"start_ms": start_ms, "end_ms": end_ms, "end_inclusive": True},
        "counts": {
            "raw_fills": len(fills),
            "raw_funding": len(funding),
            "native_USDC_fills": len(accepted),
            "excluded_fills": len(excluded_fills),
            "excluded_funding": len(excluded_funding),
        },
        "possible_fill_truncation": len(fills) == 2000,
        "possible_funding_truncation": len(funding) == 500,
        "all_returned_record_extents": {
            "first_fill_ms": min(fill_times, default=None),
            "last_fill_ms": max(fill_times, default=None),
            "first_funding_ms": min(funding_times, default=None),
            "last_funding_ms": max(funding_times, default=None),
        },
        "excluded": {"fills": excluded_fills, "funding": excluded_funding},
        "global": global_totals,
        "per_coin": per_coin,
        "episodes": all_episodes,
        "episode_statistics": _statistics(all_episodes),
        "diagnostics": diagnostics,
        "coverage_verified": False,
        "wallet_profit_verified": False,
        "live_eligible": False,
        "limitations": [
            "Reported closedPnl excludes unrealized PnL, transfers and outside-window history.",
            "Fill and funding cover different subsets/time extents; their sum is not full-window profit.",
            "Returned fill continuity cannot prove absence of missing round trips or missing funding.",
            "Fee may include builderFee; both accounting interpretations are shown without silent double counting.",
            "Gaps, censoring, flips, timing ambiguity or nonzero builder fees exclude episodes from net statistics.",
            "No trade win-rate or confidence bound estimates future cumulative-profit probability.",
            "External hedges, inventory elsewhere, entry signals and copy-execution costs are unobserved.",
        ],
    }
