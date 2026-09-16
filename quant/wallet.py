"""Public account diagnostics; no signing or exchange actions."""

from __future__ import annotations

import re
import time
from decimal import Decimal
from typing import cast

from quant.data import ENDPOINTS, _decimal, _integer, _list, _post


def _identity(network: str, address: str) -> None:
    if network not in ENDPOINTS:
        raise ValueError("network must be mainnet or testnet")
    if not isinstance(address, str) or re.fullmatch(r"0x[0-9a-fA-F]{40}", address) is None:
        raise ValueError("Expected a public 0x-prefixed 20-byte wallet address")


def _record(value: object, required: str, optional: str | None = None) -> dict[str, object]:
    if not isinstance(value, dict) or not set(required.split()) <= value.keys():
        raise ValueError(f"Expected object containing: {required}")
    if optional is not None and set(value) - set(required.split()) - set(optional.split()):
        raise ValueError(f"Allowed fields: {required} {optional}")
    return cast(dict[str, object], value)


def wallet_status(network: str, address: str) -> dict[str, object]:
    _identity(network, address)
    state = _record(_post(network, {"type": "clearinghouseState", "user": address}), "marginSummary withdrawable")
    margin = _record(state["marginSummary"], "accountValue totalMarginUsed totalNtlPos totalRawUsd", "")
    spot = _record(_post(network, {"type": "spotClearinghouseState", "user": address}), "balances")
    balances: list[dict[str, str]] = []
    for value in _list(spot["balances"]):
        row = _record(value, "coin total hold token", "entryNtl")
        if not isinstance(row["coin"], str) or not row["coin"]:
            raise ValueError("Expected spot coin name")
        _integer(row["token"], "token")
        total, hold = _decimal(row["total"], "total"), _decimal(row["hold"], "hold")
        if total < 0 or hold < 0 or hold > total:
            raise ValueError("Expected nonnegative spot balance with hold <= total")
        balances.append({"coin": row["coin"], "total": str(total), "hold": str(hold)})
    abstraction = _post(network, {"type": "userAbstraction", "user": address})
    if abstraction not in ("unifiedAccount", "portfolioMargin", "disabled", "default", "dexAbstraction"):
        raise ValueError("Unknown account abstraction state")
    fees = _record(_post(network, {"type": "userFees", "user": address}), "userAddRate userCrossRate")
    orders = _list(_post(network, {"type": "frontendOpenOrders", "user": address}))
    for order in orders:
        row = _record(order, "coin oid")
        _integer(row["oid"], "oid")
        if not isinstance(row["coin"], str) or not row["coin"]:
            raise ValueError("Expected open-order coin name")
    return {
        "network": network,
        "account_value_usdc": str(_decimal(margin["accountValue"], "accountValue")),
        "margin_used_usdc": str(_decimal(margin["totalMarginUsed"], "totalMarginUsed")),
        "perpetual_notional_usdc": str(_decimal(margin["totalNtlPos"], "totalNtlPos")),
        "withdrawable_usdc": str(_decimal(state["withdrawable"], "withdrawable")),
        "spot_balances": balances,
        "abstraction": abstraction,
        "maker_fee_rate": str(_decimal(fees["userAddRate"], "userAddRate")),
        "taker_fee_rate": str(_decimal(fees["userCrossRate"], "userCrossRate")),
        "open_order_count": len(orders),
        "snapshot_atomic": False,
    }


def _history(network: str, address: str, kind: str, start: int, end: int, cap: int) -> list[dict[str, object]]:
    pending = [(start, end)]
    result: list[dict[str, object]] = []
    for _ in range(128):
        if not pending:
            return result
        left, right = pending.pop()
        payload: dict[str, object] = {"type": kind, "user": address, "startTime": left, "endTime": right - 1}
        if kind == "userFillsByTime":
            payload["aggregateByTime"] = False
        page = _list(_post(network, payload))
        rows = [_record(value, "time") for value in page]
        for row in rows:
            stamp = _integer(row["time"], "time")
            if not left <= stamp < right:
                raise ValueError("History record outside requested window")
        if len(rows) >= cap:
            if right - left <= 1:
                raise ValueError("Ambiguous saturated history at one timestamp; exact totals unavailable")
            midpoint = (left + right) // 2
            pending.extend(((midpoint, right), (left, midpoint)))
        else:
            result.extend(rows)
    raise ValueError("History pagination exceeded 128 requests; narrow the window")


def _native_coin(value: object) -> str:
    if not isinstance(value, str) or re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]{0,31}", value) is None:
        raise ValueError("Observed costs support native perpetual fills and funding only")
    return value


def observed_costs(network: str, address: str, start_ms: int, end_ms: int) -> dict[str, object]:
    _identity(network, address)
    _integer(start_ms, "start_ms")
    _integer(end_ms, "end_ms")
    if start_ms >= end_ms or end_ms > time.time_ns() // 1_000_000:
        raise ValueError("Expected a nonempty historical [start_ms, end_ms) window")
    fills = _history(network, address, "userFillsByTime", start_ms, end_ms, 2000)
    funding = _history(network, address, "userFunding", start_ms, end_ms, 500)
    fee_total, funding_total, pnl_total = Decimal(0), Decimal(0), Decimal(0)
    makers = 0
    fill_ids: set[tuple[str, int, int]] = set()
    for value in fills:
        row = _record(
            value,
            "coin px sz side time startPosition dir closedPnl hash oid crossed fee tid feeToken",
            "builderFee liquidation twapId",
        )
        coin = _native_coin(row["coin"])
        if row["feeToken"] != "USDC" or type(row["crossed"]) is not bool or row["side"] not in ("A", "B"):
            raise ValueError("Expected USDC fee token, boolean crossed, and side A or B")
        for key in ("px", "sz"):
            if _decimal(row[key], key) <= 0:
                raise ValueError(f"{key} must be positive")
        _decimal(row["startPosition"], "startPosition")
        identity = (coin, _integer(row["tid"], "tid"), _integer(row["oid"], "oid"))
        if identity in fill_ids:
            raise ValueError("Duplicate fill identity; exact totals unavailable")
        fill_ids.add(identity)
        fee_total += _decimal(row["fee"], "fee")
        if "builderFee" in row:
            _decimal(row["builderFee"], "builderFee")
        pnl_total += _decimal(row["closedPnl"], "closedPnl")
        makers += not row["crossed"]
    funding_ids: set[tuple[str, int]] = set()
    for value in funding:
        row = _record(value, "time hash delta", "")
        delta = _record(row["delta"], "coin fundingRate szi type usdc", "nSamples")
        coin = _native_coin(delta["coin"])
        if delta["type"] != "funding":
            raise ValueError("Expected funding ledger delta")
        identity_funding = (coin, _integer(row["time"], "time"))
        if identity_funding in funding_ids:
            raise ValueError("Duplicate funding settlement")
        funding_ids.add(identity_funding)
        _decimal(delta["fundingRate"], "fundingRate")
        _decimal(delta["szi"], "szi")
        funding_total += _decimal(delta["usdc"], "usdc")
    return {
        "network": network,
        "start_ms": start_ms,
        "end_ms": end_ms,
        "fill_count": len(fills),
        "maker_fill_count": makers,
        "taker_fill_count": len(fills) - makers,
        "funding_count": len(funding),
        "fee_usdc": str(fee_total),
        "funding_usdc": str(funding_total),
        "gross_realized_pnl_usdc": str(pnl_total),
        "net_realized_after_fees_and_funding_usdc": str(pnl_total - fee_total + funding_total),
        "actual_costs_measured": bool(fills),
        "slippage_measured": False,
        "coverage_verified": False,
        "coverage_limit": "Only the latest 10000 fills are accessible; earlier omissions cannot be detected. "
        "Totals cover returned native perpetual records only; funding retention is unverified.",
        "pnl_limit": "closedPnl excludes unrealized PnL and transfers; this is not account equity PnL. "
        "Slippage requires contemporaneous arrival quotes.",
    }
