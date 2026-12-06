"""Bounded public observations for a declared prospective research study."""

from __future__ import annotations

import hashlib
import json
import time
from dataclasses import asdict
from datetime import datetime
from decimal import Decimal
from pathlib import Path
from typing import cast
from urllib.error import URLError
from uuid import uuid4

from quant import data
from quant.batch import MARKETS
from quant.candidates import signals_for
from quant.forward import FORWARD_PROTOCOL

WARMUP_HOURS = 180
CANDIDATE = "breakout_168_48"
MAX_BOOK_AGE_MS = 30_000
MAX_FUTURE_SKEW_MS = 2_000
HORIZON_MS = 90 * 24 * data.HOUR_MS
LIMITATION = (
    "The diagnostic direction restarts flat over each 180-hour window. It is not a continuous strategy position; "
    "a later evaluator must replay persisted observations with continuous state. No fills or PnL are inferred."
)


def _now_ms() -> int:
    return time.time_ns() // 1_000_000


def _write(path: Path, value: object) -> None:
    with path.open("x", encoding="utf-8") as handle:
        handle.write(json.dumps(value, default=str, indent=2, sort_keys=True, allow_nan=False) + "\n")


def _declaration(output: Path, network: str, now: int) -> tuple[dict[str, object], str]:
    expected: dict[str, object] = {
        "schema_version": 1,
        "classification": "prospective_public_observations",
        "network": network,
        "markets": [{"coin": market.coin, "asset_class": market.asset_class} for market in MARKETS],
        "candidate": CANDIDATE,
        "controls": {"flat": 0, "long": 1, "short": -1},
        "warmup_hours": WARMUP_HOURS,
        "minimum_horizon_days": 90,
        "minimum_closed_positions_per_market": 30,
        "minimum_horizon_is_not_sufficient_evidence": True,
        "max_book_age_ms": MAX_BOOK_AGE_MS,
        "max_future_clock_skew_ms": MAX_FUTURE_SKEW_MS,
        "snapshot_atomic": False,
        "forward_protocol": FORWARD_PROTOCOL,
        "live_eligible": False,
        "limitation": LIMITATION,
        "code_sha256": {
            name: hashlib.sha256(Path(__file__).with_name(name).read_bytes()).hexdigest()
            for name in (
                "observe.py",
                "data.py",
                "batch.py",
                "candidates.py",
                "experiment.py",
                "strategy.py",
                "paper.py",
                "statistics.py",
                "forward.py",
            )
        },
    }
    output.mkdir(parents=True, exist_ok=True)
    path = output / "declaration.json"
    if path.is_symlink():
        raise ValueError("Declaration must be a regular local file, not a symlink")
    if not path.exists():
        if any(output.iterdir()):
            raise ValueError("Existing observation directory has no declaration")
        expected["declared_at_ms"] = now
        expected["earliest_judgment_ms"] = now + HORIZON_MS
        _write(path, expected)
    else:
        if not path.is_file():
            raise ValueError("Declaration must be a regular local file")
        with path.open("rb") as handle:
            encoded = handle.read(65_537)
        if len(encoded) > 65_536:
            raise ValueError("Declaration exceeds 64 KiB limit")
        actual = data._object(data._decode(encoded), " ".join((*expected, "declared_at_ms", "earliest_judgment_ms")))
        started = data._integer(actual["declared_at_ms"], "declared_at_ms")
        if started > now:
            raise ValueError("Declaration timestamp is in the future")
        expected["declared_at_ms"] = started
        expected["earliest_judgment_ms"] = started + HORIZON_MS
        if json.dumps(actual, sort_keys=True) != json.dumps(expected, sort_keys=True):
            raise ValueError("Declaration differs from current code or configuration; use a new study directory")
    return expected, hashlib.sha256(path.read_bytes()).hexdigest()


def _schema(value: object, *, required: str, optional: str = "") -> dict[str, object]:
    if not isinstance(value, dict) or not set(required.split()) <= set(value) <= set(
        (required + " " + optional).split()
    ):
        raise ValueError(f"Expected fields {required}; allowed optional fields: {optional}")
    return cast(dict[str, object], value)


def _context(raw: object, coin: str) -> dict[str, object]:
    response = data._list(raw)
    if len(response) != 2:
        raise ValueError("Expected metadata and asset contexts")
    meta = _schema(response[0], required="universe collateralToken", optional="marginTables")
    if type(meta["collateralToken"]) is not int or meta["collateralToken"] != 0:
        raise ValueError("Observation markets require verified USDC collateral (collateralToken 0)")
    universe, contexts = data._list(meta["universe"]), data._list(response[1])
    if len(universe) != len(contexts):
        raise ValueError("Metadata and asset context lengths differ")
    names: list[str] = []
    for value in universe:
        if not isinstance(value, dict) or not isinstance(value.get("name"), str):
            raise ValueError("Asset metadata requires a name")
        names.append(value["name"])
    if len(set(names)) != len(names):
        raise ValueError("Duplicate asset names in metadata")
    if coin not in names:
        raise ValueError(f"Exact declared market {coin} missing from metadata")
    index = names.index(coin)
    asset = _schema(
        universe[index],
        required="name szDecimals maxLeverage",
        optional=(
            "isDelisted onlyIsolated marginMode marginTableId growthMode lastGrowthModeChangeTime "
            "lastFeeScaleChangeTime deployerFeeScale"
        ),
    )
    if "isDelisted" in asset and type(asset["isDelisted"]) is not bool:
        raise ValueError("isDelisted must be boolean")
    if asset.get("isDelisted", False):
        raise ValueError(f"Declared market {coin} is delisted")
    precision = data._integer(asset["szDecimals"], "szDecimals")
    if precision > 8 or data._integer(asset["maxLeverage"], "maxLeverage") < 1:
        raise ValueError("Invalid market precision or maximum leverage")
    if "deployerFeeScale" in asset and data._decimal(asset["deployerFeeScale"], "deployerFeeScale") < 0:
        raise ValueError("deployerFeeScale must be finite and nonnegative")
    if "lastFeeScaleChangeTime" in asset:
        changed = asset["lastFeeScaleChangeTime"]
        if not isinstance(changed, str) or "T" not in changed:
            raise ValueError("lastFeeScaleChangeTime must be an ISO datetime string")
        # Preserve the source timestamp. Missing timezone and fee history remain unknown.
        try:
            datetime.fromisoformat(changed)
        except ValueError as error:
            raise ValueError("lastFeeScaleChangeTime must be an ISO datetime string") from error
    context = _schema(
        contexts[index],
        required="oraclePx markPx funding openInterest",
        optional="dayNtlVlm dayBaseVlm impactPxs midPx premium prevDayPx",
    )
    for key in ("oraclePx", "markPx", "funding", "openInterest"):
        value = data._decimal(context[key], key)
        if key in ("oraclePx", "markPx") and value <= 0 or key == "openInterest" and value < 0:
            raise ValueError("Oracle/mark must be positive; open interest must be nonnegative")
    return {
        "metadata": asset,
        "asset_context": context,
        "collateral_token": 0,
        "source_timestamp_verified": False,
        "source_timestamp_remark": (
            "metaAndAssetCtxs has no source timestamp; receipt time cannot prove oracle freshness"
        ),
    }


def _book(raw: object, coin: str, received: int) -> dict[str, object]:
    book = data._object(raw, "coin time levels")
    if book["coin"] != coin:
        raise ValueError("L2 book symbol differs from exact declared market")
    source_time = data._integer(book["time"], "book time")
    if received - source_time > MAX_BOOK_AGE_MS or source_time - received > MAX_FUTURE_SKEW_MS:
        raise ValueError("L2 book is stale or future-dated")
    sides = data._list(book["levels"])
    if len(sides) != 2:
        raise ValueError("L2 book requires bid and ask sides")
    best: list[Decimal] = []
    for index, raw_side in enumerate(sides):
        side = data._list(raw_side)
        if not 1 <= len(side) <= 20:
            raise ValueError("L2 book requires 1 to 20 levels per side")
        prices: list[Decimal] = []
        for raw_level in side:
            level = data._object(raw_level, "px sz n")
            price, size = data._decimal(level["px"], "px"), data._decimal(level["sz"], "sz")
            if price <= 0 or size <= 0 or data._integer(level["n"], "n") < 1:
                raise ValueError("L2 prices, sizes and order counts must be positive")
            prices.append(price)
        if any(left <= right if index == 0 else left >= right for left, right in zip(prices, prices[1:], strict=False)):
            raise ValueError("L2 levels must be strictly sorted best price first")
        best.append(prices[0])
    if best[0] >= best[1]:
        raise ValueError("L2 book is crossed or locked")
    mid = sum(best, Decimal(0)) / 2
    return {"raw": book, "spread_bps": str((best[1] - best[0]) / mid * 10_000)}


def _failure(error: ValueError | URLError | TimeoutError, *, started: int) -> dict[str, object]:
    return {"status": "unavailable", "requested_at_ms": started, "received_at_ms": _now_ms(), "reason": str(error)}


def collect_observation(output: Path, *, network: str = "mainnet") -> dict[str, object]:
    """Collect one public snapshot, without positions or simulated fills."""
    if network not in data.ENDPOINTS:
        raise ValueError("network must be mainnet or testnet")
    started = _now_ms()
    declaration, declaration_hash = _declaration(output, network, started)
    end_ms = started // data.HOUR_MS * data.HOUR_MS
    start_ms = end_ms - WARMUP_HOURS * data.HOUR_MS
    context_sources: dict[str, dict[str, object]] = {}
    for dex in ("", "xyz"):
        requested = _now_ms()
        try:
            raw = data._post(network, {"type": "metaAndAssetCtxs", "dex": dex})
            context_sources[dex] = {
                "status": "observed",
                "requested_at_ms": requested,
                "received_at_ms": _now_ms(),
                "raw": raw,
            }
        except (ValueError, URLError, TimeoutError) as error:
            context_sources[dex] = _failure(error, started=requested)
    markets: list[dict[str, object]] = []
    for market in MARKETS:
        coin = market.coin
        dex = coin.split(":", 1)[0] if ":" in coin else ""
        source = context_sources[dex]
        context: dict[str, object]
        if source["status"] == "unavailable":
            context = source
        else:
            try:
                context = {
                    "status": "observed",
                    "requested_at_ms": source["requested_at_ms"],
                    "received_at_ms": source["received_at_ms"],
                    **_context(source["raw"], coin),
                }
            except ValueError as error:
                context = {**source, "status": "unavailable", "reason": str(error)}
                del context["raw"]
        requested = _now_ms()
        try:
            raw_book = data._post(network, {"type": "l2Book", "coin": coin})
            received = _now_ms()
            book = {
                "status": "observed",
                "requested_at_ms": requested,
                "received_at_ms": received,
                **_book(raw_book, coin, received),
            }
        except (ValueError, URLError, TimeoutError) as error:
            book = _failure(error, started=requested)
        requested = _now_ms()
        dataset: data.Dataset | None = None
        try:
            dataset = data.fetch_dataset(network=network, coin=coin, interval="1h", start_ms=start_ms, end_ms=end_ms)
            data.validate_dataset(dataset)
            if (dataset.network, dataset.coin, dataset.interval, dataset.start_ms, dataset.end_ms) != (
                network,
                coin,
                "1h",
                start_ms,
                end_ms,
            ):
                raise ValueError("Dataset differs from declared observation window, market or network")
            history: dict[str, object] = {
                "status": "observed",
                "requested_at_ms": requested,
                "received_at_ms": _now_ms(),
                "provenance": (
                    "Hyperliquid public candleSnapshot and fundingHistory; historical warmup is not prospective PnL"
                ),
                "dataset": {"schema_version": 1, "source": data.ENDPOINTS[network], **asdict(dataset)},
            }
        except (ValueError, URLError, TimeoutError) as error:
            history = _failure(error, started=requested)
            dataset = None
        diagnostic: dict[str, object] = {"status": "unavailable", "reason": "Validated closed history unavailable"}
        if dataset is not None:
            direction = signals_for(dataset.candles, dataset.funding, CANDIDATE)[-1]
            diagnostic = {
                "status": "observed",
                "diagnostic_warmup_reset_direction": direction,
                "observed_at_ms": _now_ms(),
                "latest_closed_candle_end_ms": end_ms,
                "continuous_position": False,
            }
        complete = all(item["status"] == "observed" for item in (context, book, history))
        markets.append(
            {
                "coin": coin,
                "asset_class": market.asset_class,
                "status": "observed" if complete else "partial",
                "context": context,
                "book": book,
                "history": history,
                "diagnostic": diagnostic,
                "pricing_session": {
                    "status": "unknown" if dex else "not_applicable",
                    "reason": (
                        "Public endpoints used here provide no authoritative RWA pricing-session flag; "
                        "no calendar inference"
                    )
                    if dex
                    else "Native crypto perpetual; no underlying stock or commodity session",
                },
            }
        )
    snapshot: dict[str, object] = {
        "schema_version": 1,
        "classification": "prospective_public_observations",
        "network": network,
        "declaration_sha256": declaration_hash,
        "started_at_ms": started,
        "completed_at_ms": _now_ms(),
        "closed_history_start_ms": start_ms,
        "closed_history_end_ms": end_ms,
        "earliest_judgment_ms": declaration["earliest_judgment_ms"],
        "complete": all(market["status"] == "observed" for market in markets),
        "snapshot_atomic": False,
        "live_eligible": False,
        "performance_evaluated": False,
        "limitation": LIMITATION,
        "markets": markets,
    }
    name = f"snapshot-{started}-{uuid4().hex}.json"
    snapshot["snapshot_file"] = name
    _write(output / name, snapshot)
    observed = sum(market["status"] == "observed" for market in markets)
    return {
        "snapshot_file": str(output / name),
        "declaration_file": str(output / "declaration.json"),
        "total_markets": len(markets),
        "observed_markets": observed,
        "failed_markets": len(markets) - observed,
        "complete": snapshot["complete"],
        "live_eligible": False,
        "performance_evaluated": False,
    }


def collect_series(output: Path, *, samples: int, network: str = "mainnet") -> dict[str, object]:
    """Collect a bounded hourly series in the foreground; never trade or evaluate."""
    if type(samples) is not int or not 1 <= samples <= 2161:
        raise ValueError("samples must be an integer from 1 to 2161 (90 days plus the first observation)")
    if network not in data.ENDPOINTS:
        raise ValueError("network must be mainnet or testnet")
    wall_start, monotonic_start = _now_ms(), time.monotonic()
    failed = 0
    for index in range(samples):
        deadline = monotonic_start + index * 3600
        while (delay := deadline - time.monotonic()) > 0:
            time.sleep(min(delay, 30))
        elapsed = time.monotonic() - monotonic_start
        if abs(_now_ms() - wall_start - round(elapsed * 1000)) > MAX_FUTURE_SKEW_MS:
            raise ValueError("Wall clock changed relative to monotonic time; stop and check clock synchronization")
        if elapsed - index * 3600 > 120:
            raise ValueError("Observation deadline missed by over 120 seconds; no catch-up snapshots are fabricated")
        result = collect_observation(output, network=network)
        failed += int(result["complete"] is not True)
        print(json.dumps({"sample": index + 1, **result}, sort_keys=True), flush=True)
    return {
        "completed_samples": samples,
        "failed_samples": failed,
        "complete": failed == 0,
        "live_eligible": False,
        "performance_evaluated": False,
    }
