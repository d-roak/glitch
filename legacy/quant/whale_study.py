"""Offline wallet evidence summaries; not a copy-trading performance estimate."""

from __future__ import annotations

import hashlib
import json
from decimal import Decimal, InvalidOperation, localcontext
from pathlib import Path
from typing import cast

from quant.whale_analysis import analyze_fills
from quant.whale_data import load_capture


def _number(value: object) -> Decimal:
    if not isinstance(value, str) or not 1 <= len(value) <= 80:
        raise ValueError("Expected a bounded decimal string")
    try:
        result = Decimal(value)
    except InvalidOperation as error:
        raise ValueError("Expected a decimal string") from error
    if not result.is_finite() or len(result.as_tuple().digits) > 28 or abs(result.adjusted()) > 24:
        raise ValueError("Expected a finite, bounded monetary value")
    return result


def _series(raw: object) -> list[tuple[int, Decimal]]:
    if not isinstance(raw, list) or not 1 <= len(raw) <= 50_000:
        raise ValueError("Expected a nonempty bounded history")
    result: list[tuple[int, Decimal]] = []
    for row in raw:
        if (
            not isinstance(row, list)
            or len(row) != 2
            or type(row[0]) is not int
            or not 0 <= row[0] <= 2**53
            or (result and row[0] <= result[-1][0])
        ):
            raise ValueError("History timestamps must be bounded and strictly increasing")
        result.append((row[0], _number(row[1])))
    return result


def summarize_portfolio(raw: object, *, received_ms: int | None = None) -> dict[str, object]:
    if received_ms is not None and (type(received_ms) is not int or not 0 <= received_ms <= 2**53):
        raise ValueError("Expected a bounded response receipt timestamp")
    if not isinstance(raw, list) or not 1 <= len(raw) <= 8:
        raise ValueError("Expected one to eight portfolio windows")
    result: dict[str, object] = {}
    allowed = {"day", "week", "month", "allTime", "perpDay", "perpWeek", "perpMonth", "perpAllTime"}
    for item in raw:
        if (
            not isinstance(item, list)
            or len(item) != 2
            or not isinstance(item[0], str)
            or item[0] not in allowed
            or item[0] in result
            or not isinstance(item[1], dict)
            or set(item[1]) != {"accountValueHistory", "pnlHistory", "vlm"}
        ):
            raise ValueError("Expected a unique supported portfolio window with exact history fields")
        name, values = item
        pnl, equity = _series(values["pnlHistory"]), _series(values["accountValueHistory"])
        if received_ms is not None and max(pnl[-1][0], equity[-1][0]) > received_ms:
            raise ValueError("Portfolio point is after its response receipt")
        volume = _number(values["vlm"])
        if volume < 0:
            raise ValueError("Reported volume must be nonnegative")
        with localcontext() as context:
            context.prec = 80
            peak, drawdown = pnl[0][1], Decimal(0)
            for _, value in pnl:
                peak = max(peak, value)
                drawdown = max(drawdown, peak - value)
            pnl_change = pnl[-1][1] - pnl[0][1]
        result[name] = {
            "exchange_pnl_change": str(pnl_change),
            "sampled_pnl_drawdown_usd": str(drawdown),
            "pnl_points": len(pnl),
            "start_ms": pnl[0][0],
            "end_ms": pnl[-1][0],
            "account_value_first": str(equity[0][1]),
            "account_value_last": str(equity[-1][1]),
            "account_value_start_ms": equity[0][0],
            "account_value_end_ms": equity[-1][0],
            "reported_volume": str(volume),
            # Deposits and withdrawals are not collected; account value changes
            # cannot be promoted to cashflow-adjusted investment returns.
            "cashflow_adjusted_return": None,
        }
    return result


def write_study(capture: Path, output: Path) -> dict[str, object]:
    """Summarize verified archived responses without any network or wallet access."""
    if output.exists() or any(path.is_symlink() for path in (output, *output.parents)):
        raise ValueError("Study output must be new and must not contain symlinks")
    loaded = load_capture(capture)
    declaration = cast(dict[str, object], loaded["declaration"])
    files = cast(list[dict[str, object]], cast(dict[str, object], loaded["manifest"])["files"])
    portfolio_receipts = {
        cast(str, cast(dict[str, object], row["request"])["user"]): row["received_ms"]
        for row in files
        if row["kind"] == "portfolio"
    }
    accounts: list[dict[str, object]] = []
    for raw in cast(list[dict[str, object]], loaded["accounts"]):
        row: dict[str, object] = {
            "address": raw["address"],
            "fills_page_saturated": raw["fills_truncated"],
            "funding_page_saturated": raw["funding_truncated"],
            "portfolio": None,
            "activity": None,
            "errors": [],
        }
        errors = cast(list[str], row["errors"])
        if raw["portfolio"] is None:
            errors.append("Portfolio response unavailable")
        else:
            try:
                receipt = portfolio_receipts[cast(str, raw["address"])]
                if type(receipt) is not int:
                    raise ValueError("Portfolio response receipt must be an integer timestamp")
                row["portfolio"] = summarize_portfolio(raw["portfolio"], received_ms=receipt)
            except ValueError as error:
                errors.append(f"Portfolio rejected: {error}")
        if raw["userFillsByTime"] is None or raw["userFunding"] is None:
            errors.append("Fill or funding response unavailable; missing history is not zero activity")
        else:
            try:
                row["activity"] = analyze_fills(
                    raw["userFillsByTime"],
                    raw["userFunding"],
                    start_ms=cast(int, declaration["start_ms"]),
                    end_ms=cast(int, declaration["end_ms"]),
                )
            except ValueError as error:
                errors.append(f"Activity rejected: {error}")
        accounts.append(row)
    source_hashes = {
        name: hashlib.sha256(Path(__file__).with_name(name).read_bytes()).hexdigest()
        for name in ("whale_study.py", "whale_analysis.py", "whale_data.py")
    }
    report: dict[str, object] = {
        "version": 1,
        "capture_manifest_sha256": hashlib.sha256((capture / "manifest.json").read_bytes()).hexdigest(),
        "source_sha256": source_hashes,
        "capture_status": cast(dict[str, object], loaded["manifest"])["status"],
        "analysis_complete": cast(dict[str, object], loaded["manifest"])["status"] == "complete"
        and bool(accounts)
        and all(not row["errors"] for row in accounts),
        "window": {key: declaration[key] for key in ("start_ms", "end_ms")},
        "selection_rule": declaration["selection_rule"],
        "posthoc": declaration.get("posthoc", False),
        "leaderboard_cached": declaration.get("leaderboard_cached", False),
        "selection": loaded["selection"],
        "accounts": accounts,
        "live_eligible": False,
        "limitations": [
            "Retrospective purposive wallet selection; not representative or forward evidence.",
            "Leaderboard profit does not establish an observable, executable trading strategy.",
            "One history page; unsaturated responses still cannot prove complete global retention.",
            "Position snapshots are archived separately; closed PnL omits changing unrealized PnL.",
            "Cross-wallet, spot and external-venue hedges are unknown. No copy-trading returns inferred.",
            "No cashflow-adjusted return, confidence interval or probability of future profit estimated.",
            "Portfolio windows and account snapshots have their own timestamps; they are not synchronized to fills.",
        ],
    }
    output.parent.mkdir(parents=True, exist_ok=True)
    with output.open("x") as handle:
        json.dump(report, handle, indent=2, sort_keys=True, allow_nan=False)
        handle.write("\n")
    return report
