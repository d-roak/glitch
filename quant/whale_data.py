"""Bounded, read-only public whale cohort collection; no wallet configuration."""

from __future__ import annotations

import hashlib
import json
import math
import re
import time
from decimal import Decimal, InvalidOperation
from pathlib import Path
from typing import cast
from urllib.error import HTTPError, URLError
from urllib.request import Request, urlopen

from quant.public_http import PublicRequestBudgetError, admit_request, defer_after_429, public_request_budget

LEADERBOARD = "https://stats-data.hyperliquid.xyz/Mainnet/leaderboard"
INFO = "https://api.hyperliquid.xyz/info"
MAX_BYTES = 64 * 1024 * 1024
DAY_MS = 86_400_000
KINDS = ("portfolio", "clearinghouseState", "userFillsByTime", "userFunding")
ORIGINAL_RULE = "top3_month_usd_pnl_account_ge_1m_positive_month_and_available_alltime_plus_topvolume_nonpositive_month"
ACTIVE_RULE = "posthoc_top1_month_usd_pnl_positive_month_volume_account_ge_1m_positive_available_alltime"


def _object(value: object, required: str, optional: str = "") -> dict[str, object]:
    if not isinstance(value, dict) or not set(required.split()) <= set(value) <= set(
        (required + " " + optional).split()
    ):
        raise ValueError("Unexpected object fields")
    return cast(dict[str, object], value)


def _list(value: object) -> list[object]:
    if not isinstance(value, list):
        raise ValueError("Expected array")
    return cast(list[object], value)


def _number(value: object) -> Decimal:
    if not isinstance(value, str) or len(value) > 100:
        raise ValueError("Expected bounded decimal string")
    try:
        number = Decimal(value)
    except InvalidOperation:
        raise ValueError("Expected finite decimal string") from None
    if not number.is_finite() or abs(number.adjusted()) > 100 or abs(number) > Decimal("1e30"):
        raise ValueError("Expected finite bounded decimal")
    return number


def _decode(raw: bytes) -> object:
    def pairs(items: list[tuple[str, object]]) -> dict[str, object]:
        result: dict[str, object] = {}
        for key, value in items:
            if key in result:
                raise ValueError("Duplicate JSON field")
            result[key] = value
        return result

    def constant(value: str) -> object:
        raise ValueError("Nonfinite JSON number")

    def finite_float(value: str) -> float:
        number = float(value)
        if not math.isfinite(number):
            raise ValueError("Nonfinite JSON number")
        return number

    if len(raw) > MAX_BYTES:
        raise ValueError("Response exceeds 64 MiB")
    return cast(object, json.loads(raw, object_pairs_hook=pairs, parse_constant=constant, parse_float=finite_float))


def _write(path: Path, value: object, *, replace: bool = False) -> None:
    with path.open("w" if replace else "x") as handle:
        json.dump(value, handle, indent=2, sort_keys=True, allow_nan=False)
        handle.write("\n")


def _read(path: Path) -> bytes:
    if path.is_symlink() or not path.is_file():
        raise ValueError("Expected regular archived file")
    with path.open("rb") as handle:
        raw = handle.read(MAX_BYTES + 1)
    if len(raw) > MAX_BYTES:
        raise ValueError("Archived file exceeds size bound")
    return raw


def _hash(raw: bytes) -> str:
    return hashlib.sha256(raw).hexdigest()


def select_cohort(value: object, *, active_only: bool = False) -> list[dict[str, object]]:
    """Purposive leaderboard selection, never a representative performance sample."""
    if type(active_only) is not bool:
        raise ValueError("active_only must be boolean")
    rows = _list(_object(value, "leaderboardRows")["leaderboardRows"])
    if len(rows) > 100_000:
        raise ValueError("Leaderboard exceeds 100000 rows")
    seen: set[str] = set()
    eligible: list[dict[str, object]] = []
    for value in rows:
        row = _object(value, "ethAddress accountValue windowPerformances", "displayName prize")
        address = row["ethAddress"]
        if not isinstance(address, str) or not re.fullmatch(r"0x[0-9a-fA-F]{40}", address) or address.lower() in seen:
            raise ValueError("Invalid or duplicate public account address")
        address = address.lower()
        seen.add(address)
        account = _number(row["accountValue"])
        windows: dict[str, dict[str, object]] = {}
        for pair in _list(row["windowPerformances"]):
            pair = _list(pair)
            if len(pair) != 2 or pair[0] not in ("day", "week", "month", "allTime"):
                raise ValueError("Unknown leaderboard window")
            name = str(pair[0])
            if name in windows:
                raise ValueError("Duplicate leaderboard window")
            performance = _object(pair[1], "pnl roi vlm")
            for field in ("pnl", "roi", "vlm"):
                _number(performance[field])
            if _number(performance["vlm"]) < 0:
                raise ValueError("Negative leaderboard volume")
            windows[name] = performance
        if "month" not in windows:
            raise ValueError("Missing monthly performance")
        if account < 1_000_000:
            continue
        eligible.append(
            {
                "address": address,
                "account_value": str(account),
                "month_pnl": windows["month"]["pnl"],
                "month_volume": windows["month"]["vlm"],
                "all_time_pnl": windows["allTime"]["pnl"] if "allTime" in windows else None,
            }
        )
    winners = [
        row
        for row in eligible
        if _number(row["month_pnl"]) > 0 and (row["all_time_pnl"] is None or _number(row["all_time_pnl"]) > 0)
    ]
    winners.sort(key=lambda row: (-_number(row["month_pnl"]), str(row["address"])))
    if active_only:
        return [{**row, "role": "winner"} for row in winners if _number(row["month_volume"]) > 0][:1]
    comparisons = [row for row in eligible if _number(row["month_pnl"]) <= 0 and _number(row["month_volume"]) > 0]
    comparisons.sort(key=lambda row: (-_number(row["month_volume"]), str(row["address"])))
    return [{**row, "role": "winner"} for row in winners[:3]] + [
        {**row, "role": "comparison"} for row in comparisons[:1]
    ]


def _request(output: Path, manifest: dict[str, object], name: str, payload: dict[str, object] | None) -> object:
    files = cast(list[dict[str, object]], manifest["files"])
    if len(files) >= 17:
        raise ValueError("Request cap reached")
    kind = "leaderboard" if payload is None else str(payload["type"])
    if kind not in (*KINDS, "leaderboard"):
        raise ValueError("Unsupported public request")
    # Reserve 120 for portfolio/history; never alter shared frozen admission code.
    weight_type = (
        "meta" if payload is None else ("clearinghouseState" if kind == "clearinghouseState" else "userFillsByTime")
    )
    admit_request({"type": weight_type})
    url = LEADERBOARD if payload is None else INFO
    request = Request(
        url,
        data=None if payload is None else json.dumps(payload).encode(),
        method="GET" if payload is None else "POST",
        headers={"Content-Type": "application/json"},
    )
    entry: dict[str, object] = {
        "name": name,
        "kind": kind,
        "request": payload,
        "url": url,
        "started_ms": time.time_ns() // 1_000_000,
        "received_ms": None,
        "status": None,
        "sha256": None,
        "bytes": None,
        "truncated": False,
        "oversized": False,
    }
    files.append(entry)
    _write(output / "manifest.json", manifest, replace=True)
    error: HTTPError | None = None
    try:
        response = urlopen(request, timeout=30)
    except HTTPError as cause:
        response = cause
        error = cause
    with response:
        raw = response.read(MAX_BYTES + 1)
        entry["status"] = response.status
    entry["received_ms"] = time.time_ns() // 1_000_000
    entry["oversized"] = len(raw) > MAX_BYTES
    # Preserve even rejected/invalid responses before inspecting their content.
    with (output / name).open("xb") as handle:
        handle.write(raw)
    entry["sha256"], entry["bytes"] = _hash(raw), len(raw)
    _write(output / "manifest.json", manifest, replace=True)
    if error is not None:
        if error.code == 429:
            defer_after_429(error, attempt=0)
        raise ValueError(f"HTTP {error.code}; collection stopped without retry")
    value = _decode(raw)
    if kind in ("userFillsByTime", "userFunding"):
        rows = _list(value)
        cap = 2000 if kind == "userFillsByTime" else 500
        if len(rows) > cap:
            raise ValueError("History response exceeds documented page cap")
        entry["truncated"] = len(rows) == cap
        for row in rows:
            if not isinstance(row, dict) or type(row.get("time")) is not int or payload is None:
                raise ValueError("History record requires integer time")
            if not cast(int, payload["startTime"]) <= row["time"] <= cast(int, payload["endTime"]):
                raise ValueError("History event outside inclusive requested window")
    elif kind == "portfolio":
        _list(value)
    elif kind == "clearinghouseState" and not isinstance(value, dict):
        raise ValueError("Account state requires object")
    _write(output / "manifest.json", manifest, replace=True)
    return value


def fetch_leaderboard(output: Path, *, active_only: bool = False, cached_from: Path | None = None) -> dict[str, object]:
    if type(active_only) is not bool or (cached_from is not None and not active_only):
        raise ValueError("Cache reuse requires the explicit posthoc active study")
    cached = load_capture(cached_from) if cached_from is not None else None
    if output.exists() or any(path.is_symlink() for path in (output, *output.parents)):
        raise ValueError("Capture output must not exist or contain symlinks")
    output.mkdir(parents=True)
    (output / "source").mkdir()
    code: dict[str, str] = {}
    for name in ("whale_data.py", "public_http.py"):
        raw = Path(__file__).with_name(name).read_bytes()
        (output / "source" / name).write_bytes(raw)
        code[name] = _hash(raw)
    end = time.time_ns() // 1_000_000
    declaration: dict[str, object] = {
        "version": 1,
        "start_ms": end - (30 if active_only else 1) * DAY_MS,
        "end_ms": end,
        "max_requests": 5 if active_only else 17,
        "max_accounts": 1 if active_only else 4,
        "global_fill_cap": 10000,
        "history_page_only": True,
        "source_sha256": code,
        "selection_rule": ACTIVE_RULE if active_only else ORIGINAL_RULE,
        "posthoc": active_only,
        "leaderboard_cached": cached_from is not None,
    }
    _write(output / "declaration.json", declaration)
    manifest: dict[str, object] = {
        "status": "collecting_leaderboard",
        "reason": None,
        "files": [],
        "declaration_sha256": _hash(_read(output / "declaration.json")),
        "selection_sha256": None,
    }
    _write(output / "manifest.json", manifest)
    try:
        if cached_from is not None and cached is not None:
            cached_manifest = cast(dict[str, object], cached["manifest"])
            cached_entry = dict(cast(list[dict[str, object]], cached_manifest["files"])[0])
            if cached_entry["status"] != 200:
                raise ValueError("Cached leaderboard request was not successful")
            raw = _read(cached_from / "leaderboard.json")
            (output / "leaderboard.json").write_bytes(raw)
            manifest["files"] = [cached_entry]
            value = _decode(raw)
        else:
            with public_request_budget(max_requests=1, retry_429=False):
                value = _request(output, manifest, "leaderboard.json", None)
        selected = select_cohort(value, active_only=active_only)
        if not selected:
            raise ValueError("No eligible cohort")
        _write(output / "selection.json", selected)
        manifest["selection_sha256"] = _hash(_read(output / "selection.json"))
        manifest["status"] = "leaderboard_ready"
    except (ValueError, OSError, URLError, PublicRequestBudgetError) as error:
        manifest["status"], manifest["reason"] = "partial", type(error).__name__
    _write(output / "manifest.json", manifest, replace=True)
    return manifest


def collect_accounts(output: Path) -> dict[str, object]:
    loaded = load_capture(output)
    manifest = cast(dict[str, object], loaded["manifest"])
    if manifest["status"] != "leaderboard_ready":
        raise ValueError("Only a fresh frozen selection may start account collection")
    declaration = cast(dict[str, object], loaded["declaration"])
    selected = cast(list[dict[str, object]], loaded["selection"])
    manifest["status"] = "collecting_accounts"
    _write(output / "manifest.json", manifest, replace=True)
    fills = 0
    try:
        with public_request_budget(max_requests=4 * len(selected), retry_429=False):
            for index, row in enumerate(selected, start=1):
                for kind in KINDS:
                    payload: dict[str, object] = {"type": kind, "user": row["address"]}
                    if kind in ("userFillsByTime", "userFunding"):
                        payload.update(startTime=declaration["start_ms"], endTime=declaration["end_ms"])
                    if kind == "userFillsByTime":
                        payload["aggregateByTime"] = False
                    value = _request(output, manifest, f"account-{index:02}-{kind}.json", payload)
                    if kind == "userFillsByTime":
                        fills += len(_list(value))
                        if fills > 10000:
                            raise ValueError("Global fill cap exceeded")
        manifest["status"] = "complete"
    except (ValueError, OSError, URLError, PublicRequestBudgetError) as error:
        manifest["status"], manifest["reason"] = "partial", type(error).__name__
    _write(output / "manifest.json", manifest, replace=True)
    return manifest


def load_capture(output: Path) -> dict[str, object]:
    """Validate provenance and expose raw public payloads for offline analysis."""
    if any(path.is_symlink() for path in (output, *output.parents)):
        raise ValueError("Capture paths must not contain symlinks")
    manifest = _object(
        _decode(_read(output / "manifest.json")), "status reason files declaration_sha256 selection_sha256"
    )
    raw = _read(output / "declaration.json")
    if _hash(raw) != manifest["declaration_sha256"]:
        raise ValueError("Declaration hash mismatch")
    declaration = _object(
        _decode(raw),
        "version start_ms end_ms max_requests max_accounts global_fill_cap "
        "history_page_only source_sha256 selection_rule",
        "posthoc leaderboard_cached",
    )
    active_only = declaration.get("posthoc", False)
    if type(active_only) is not bool or type(declaration.get("leaderboard_cached", False)) is not bool:
        raise ValueError("Expected explicit boolean capture flags")
    if (
        declaration["version"] != 1
        or declaration["max_requests"] != (5 if active_only else 17)
        or declaration["max_accounts"] != (1 if active_only else 4)
        or declaration["selection_rule"] != (ACTIVE_RULE if active_only else ORIGINAL_RULE)
        or declaration["global_fill_cap"] != 10000
        or declaration["history_page_only"] is not True
        or type(declaration["start_ms"]) is not int
        or type(declaration["end_ms"]) is not int
        or declaration["start_ms"] <= 0
        or declaration["end_ms"] - declaration["start_ms"] != (30 if active_only else 1) * DAY_MS
    ):
        raise ValueError("Invalid fixed capture declaration")
    code = _object(declaration["source_sha256"], "whale_data.py public_http.py")
    for source_name, digest in code.items():
        if _hash(_read(output / "source" / source_name)) != digest:
            raise ValueError("Archived source hash mismatch")
    selected: list[dict[str, object]] = []
    if manifest["selection_sha256"] is not None:
        raw = _read(output / "selection.json")
        if _hash(raw) != manifest["selection_sha256"]:
            raise ValueError("Selection hash mismatch")
        selected = cast(list[dict[str, object]], _list(_decode(raw)))
        if not 1 <= len(selected) <= (1 if active_only else 4):
            raise ValueError("Cohort exceeds fixed account bound")
    payloads: dict[str, object] = {}
    truncated: dict[str, bool] = {}
    files = _list(manifest["files"])
    if len(files) > 17:
        raise ValueError("Capture exceeds request bound")
    expected_files: list[tuple[str, dict[str, object] | None]] = [("leaderboard.json", None)]
    for index, selected_account in enumerate(selected, start=1):
        for kind in KINDS:
            request: dict[str, object] = {"type": kind, "user": selected_account["address"]}
            if kind in ("userFillsByTime", "userFunding"):
                request.update(startTime=declaration["start_ms"], endTime=declaration["end_ms"])
            if kind == "userFillsByTime":
                request["aggregateByTime"] = False
            expected_files.append((f"account-{index:02}-{kind}.json", request))
    if len(files) > len(expected_files) or (manifest["status"] == "complete" and len(files) != len(expected_files)):
        raise ValueError("Unexpected account request count")
    for index, value in enumerate(files):
        row = _object(value, "name kind request url started_ms received_ms status sha256 bytes truncated oversized")
        name = row["name"]
        expected_name, expected_request = expected_files[index]
        if name != expected_name or row["request"] != expected_request:
            raise ValueError("Archived account request differs from frozen cohort/window")
        if row["url"] != (LEADERBOARD if expected_request is None else INFO):
            raise ValueError("Unexpected archive request URL")
        if row["kind"] != ("leaderboard" if expected_request is None else expected_request["type"]):
            raise ValueError("Unexpected archive request kind")
        if (
            not isinstance(name, str)
            or not re.fullmatch(
                r"leaderboard\.json|account-0[1-4]-(portfolio|clearinghouseState|userFillsByTime|userFunding)\.json",
                name,
            )
            or name in payloads
        ):
            raise ValueError("Invalid archive filename")
        if row["sha256"] is None:
            continue
        raw = _read(output / name)
        if _hash(raw) != row["sha256"] or len(raw) != row["bytes"]:
            raise ValueError("Response hash mismatch")
        if row["status"] == 200:
            payloads[name] = _decode(raw)
            truncated[name] = row["truncated"] is True
    if selected and select_cohort(payloads["leaderboard.json"], active_only=active_only) != selected:
        raise ValueError("Frozen cohort does not match its declared selection rule")
    accounts: list[dict[str, object]] = []
    for index, row in enumerate(selected, start=1):
        account: dict[str, object] = {"address": row["address"]}
        for kind in KINDS:
            name = f"account-{index:02}-{kind}.json"
            account[kind] = payloads.get(name)
        account["fills_truncated"] = truncated.get(f"account-{index:02}-userFillsByTime.json", False)
        account["funding_truncated"] = truncated.get(f"account-{index:02}-userFunding.json", False)
        accounts.append(account)
    return {"declaration": declaration, "selection": selected, "accounts": accounts, "manifest": manifest}
