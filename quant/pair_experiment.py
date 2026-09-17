"""Predeclared relative-value experiments with bounded public downloads and offline replay."""

from __future__ import annotations

import hashlib
import json
import time
from decimal import Decimal
from pathlib import Path
from urllib.error import HTTPError, URLError

from quant import data
from quant.public_http import PublicRequestBudgetError, public_request_budget
from quant.relative import evaluate_pair

PAIRS = (("BTC", "ETH"), ("ETH", "SOL"), ("xyz:SP500", "xyz:XYZ100"), ("xyz:GOLD", "xyz:SILVER"))
COINS = tuple(dict.fromkeys(coin for pair in PAIRS for coin in pair))
MAX_REQUESTS = 50


def _json(value: object) -> str:
    return json.dumps(value, sort_keys=True, indent=2, allow_nan=False) + "\n"


def _write(path: Path, value: object) -> None:
    with path.open("x", encoding="utf-8") as handle:
        handle.write(_json(value))


def _read(path: Path) -> object:
    if path.is_symlink() or not path.is_file():
        raise ValueError("Experiment artifacts must be regular files, not symlinks")
    with path.open("rb") as handle:
        return data._decode(handle.read(data.MAX_BYTES + 1))


def _digest(path: Path) -> str:
    if path.is_symlink() or not path.is_file():
        raise ValueError("Experiment artifacts must be regular files, not symlinks")
    with path.open("rb") as handle:
        raw = handle.read(data.MAX_BYTES + 1)
    if len(raw) > data.MAX_BYTES:
        raise ValueError("Experiment artifact exceeds the 16 MiB limit")
    return hashlib.sha256(raw).hexdigest()


def _declaration(hours: int, end_ms: int) -> dict[str, object]:
    return {
        "schema_version": 1,
        "network": "mainnet",
        "interval": "5m",
        "hours": hours,
        "start_ms": end_ms - hours * data.HOUR_MS,
        "end_ms": end_ms,
        "pairs": [list(pair) for pair in PAIRS],
        "coins": list(COINS),
        "native_fee_bps_per_fill": "4.5",
        "rwa_fee_bps_per_fill": "9",
        "max_public_request_attempts": MAX_REQUESTS,
        "initial_usdc_per_independent_experiment": "100",
        "protocol": {
            "model": "training_only_ols_log_residual_with_intercept",
            "chronological_split": "60pct_train_20pct_validation_20pct_holdout_aligned_to_utc_hours",
            "hedge_beta_min": "0.25",
            "hedge_beta_max": "4",
            "half_life_min_bars": 1,
            "half_life_max_bars": 12,
            "entry_abs_zscore_min": "2",
            "entry_abs_zscore_max_exclusive": "4",
            "convergence_abs_zscore": "0.5",
            "relationship_break_abs_zscore": "4",
            "relationship_break_stops_segment_entries": True,
            "terminal_exit": "last_covered_candle_open_before_uncovered_funding_boundary",
            "max_holding_bars_before_exit_instruction": 12,
            "gross_entry_fraction_including_entry_fees": "0.5",
            "min_leg_notional_usdc": "10",
            "max_rounded_hedge_ratio_deviation_fraction": "0.05",
            "entry_expected_convergence_cost_buffer_bps": "2",
            "base_slippage_bps_per_fill": "2",
            "stress_slippage_bps_per_fill": "10",
            "stress_fee_multiplier": "2",
            "base_execution_delay_bars": 1,
            "stress_execution_delay_bars": 2,
            "funding_stress": "discard_credits_keep_debits",
            "min_holdout_closed_pairs": 30,
            "max_holdout_drawdown_fraction": "0.05",
        },
        "classification": "historical_exploration_not_prospective_evidence",
        "live_eligible": False,
        "code_sha256": {
            name: _digest(Path(__file__).with_name(name))
            for name in ("relative.py", "pair_experiment.py", "data.py", "public_http.py")
        },
    }


def _precision(value: object, dex: str) -> dict[str, int]:
    if not isinstance(value, dict) or type(value.get("collateralToken")) is not int or value["collateralToken"] != 0:
        raise ValueError("Pair research requires verified USDC collateral (collateralToken 0)")
    result: dict[str, int] = {}
    seen: set[str] = set()
    for row in data._list(value.get("universe")):
        if not isinstance(row, dict) or not isinstance(row.get("name"), str):
            raise ValueError("Malformed asset metadata")
        name = row["name"]
        if name in seen:
            raise ValueError("Duplicate asset metadata")
        seen.add(name)
        if name not in COINS or (name.split(":", 1)[0] if ":" in name else "native") != dex:
            continue
        if type(row.get("isDelisted", False)) is not bool:
            raise ValueError("isDelisted must be a boolean")
        if row.get("isDelisted", False):
            continue
        precision = data._integer(row.get("szDecimals"), "szDecimals")
        if precision > 6:
            raise ValueError("szDecimals must be between 0 and 6")
        result[name] = precision
    return result


def _failure(identifier: str, reason: str) -> dict[str, object]:
    return {"identifier": identifier, "status": "untestable", "reason": reason, "file": None, "sha256": None}


def _success(identifier: str, path: Path) -> dict[str, object]:
    return {"identifier": identifier, "status": "saved", "reason": None, "file": path.name, "sha256": _digest(path)}


def _collect(output: Path, start_ms: int, end_ms: int) -> dict[str, object]:
    metadata: list[dict[str, object]] = []
    datasets: list[dict[str, object]] = []
    precision: dict[str, int] = {}
    stopped: str | None = None
    with public_request_budget(max_requests=MAX_REQUESTS) as budget:
        for dex in ("native", "xyz"):
            if stopped is not None:
                metadata.append(_failure(dex, stopped))
                continue
            try:
                payload: dict[str, object] = {"type": "meta"}
                if dex != "native":
                    payload["dex"] = dex
                meta = data._post("mainnet", payload)
                known = _precision(meta, dex)
                path = output / f"{dex}-metadata.json"
                _write(path, meta)
                precision.update(known)
                metadata.append(_success(dex, path))
            except (ValueError, URLError, TimeoutError, PublicRequestBudgetError) as error:
                if isinstance(error, PublicRequestBudgetError) or isinstance(error, HTTPError) and error.code == 429:
                    stopped = f"Public collection stopped: {error}"
                metadata.append(_failure(dex, str(error)))
        for coin in COINS:
            if stopped is not None:
                datasets.append(_failure(coin, stopped))
                continue
            if coin not in precision:
                datasets.append(_failure(coin, "No validated active USDC market metadata"))
                continue
            try:
                dataset = data.fetch_dataset(
                    network="mainnet", coin=coin, interval="5m", start_ms=start_ms, end_ms=end_ms
                )
                path = output / f"{coin.replace(':', '-')}-dataset.json"
                data.save_dataset(dataset, path)
                datasets.append(_success(coin, path))
            except (ValueError, URLError, TimeoutError, PublicRequestBudgetError) as error:
                if isinstance(error, PublicRequestBudgetError) or isinstance(error, HTTPError) and error.code == 429:
                    stopped = f"Public collection stopped: {error}"
                datasets.append(_failure(coin, str(error)))
        requests = budget.requests
    return {"schema_version": 1, "metadata": metadata, "datasets": datasets, "request_attempts": requests}


def _artifact(output: Path, raw: object, identifier: str, filename: str) -> tuple[Path | None, str | None]:
    row = data._object(raw, "identifier status reason file sha256")
    if row["identifier"] != identifier:
        raise ValueError("Collection identifiers differ from the frozen experiment")
    if row["status"] == "untestable":
        if (
            not isinstance(row["reason"], str)
            or not row["reason"]
            or row["file"] is not None
            or row["sha256"] is not None
        ):
            raise ValueError("Malformed untestable collection entry")
        return None, row["reason"]
    path = output / filename
    if (
        row["status"] != "saved"
        or row["reason"] is not None
        or row["file"] != filename
        or row["sha256"] != _digest(path)
    ):
        raise ValueError("Saved collection artifact differs from its provenance")
    return path, None


def _reports(output: Path, declaration: dict[str, object], collection: object) -> list[dict[str, object]]:
    manifest = data._object(collection, "schema_version metadata datasets request_attempts")
    if type(manifest["schema_version"]) is not int or manifest["schema_version"] != 1:
        raise ValueError("Unsupported collection schema")
    if data._integer(manifest["request_attempts"], "request_attempts") > MAX_REQUESTS:
        raise ValueError("Collection exceeded its public request budget")
    metadata, entries = data._list(manifest["metadata"]), data._list(manifest["datasets"])
    if len(metadata) != 2 or len(entries) != len(COINS):
        raise ValueError("Collection does not cover the frozen universe")
    precision: dict[str, int] = {}
    datasets: dict[str, data.Dataset] = {}
    files: dict[str, Path] = {}
    failures: dict[str, str] = {}
    for dex, raw in zip(("native", "xyz"), metadata, strict=True):
        path, _ = _artifact(output, raw, dex, f"{dex}-metadata.json")
        if path is not None:
            precision.update(_precision(_read(path), dex))
    for coin, raw in zip(COINS, entries, strict=True):
        path, reason = _artifact(output, raw, coin, f"{coin.replace(':', '-')}-dataset.json")
        if path is None:
            if reason is None:
                raise ValueError("Missing collection failure reason")
            failures[coin] = reason
            continue
        dataset = data.load_dataset(path)
        if (
            coin not in precision
            or dataset.coin != coin
            or dataset.network != "mainnet"
            or dataset.interval != "5m"
            or dataset.start_ms != declaration["start_ms"]
            or dataset.end_ms != declaration["end_ms"]
        ):
            raise ValueError("Saved pair dataset differs from frozen inputs or active metadata")
        datasets[coin], files[coin] = dataset, path
    reports: list[dict[str, object]] = []
    for left, right in PAIRS:
        if left in failures or right in failures:
            report: dict[str, object] = {
                "schema_version": 1,
                "pair": [left, right],
                "decision": "untestable",
                "reasons": [f"{coin}: {failures[coin]}" for coin in (left, right) if coin in failures],
                "live_eligible": False,
            }
        else:
            try:
                report = evaluate_pair(
                    datasets[left],
                    datasets[right],
                    left_sz_decimals=precision[left],
                    right_sz_decimals=precision[right],
                    fee_bps=Decimal("9" if ":" in left else "4.5"),
                )
            except ValueError as error:
                report = {
                    "schema_version": 1,
                    "pair": [left, right],
                    "decision": "untestable",
                    "reasons": [str(error)],
                    "live_eligible": False,
                }
        report["provenance"] = {
            "declaration_sha256": _digest(output / "declaration.json"),
            "collection_sha256": _digest(output / "collection.json"),
            "datasets": [
                {"coin": coin, "file": files[coin].name, "sha256": _digest(files[coin])}
                for coin in (left, right)
                if coin in files
            ],
        }
        reports.append(report)
    return reports


def run_pairs(output: Path, *, hours: int = 336, replay: bool = False) -> dict[str, object]:
    """Run once in a new directory; replay never contacts the network or changes artifacts."""
    if type(hours) is not int or not 168 <= hours <= 336:
        raise ValueError("hours must be an integer between 168 and 336")
    if output.is_symlink():
        raise ValueError("Experiment directory must not be a symlink")
    if replay:
        raw = _read(output / "declaration.json")
        if not isinstance(raw, dict):
            raise ValueError("Expected a saved experiment declaration")
        end_ms = data._integer(raw.get("end_ms"), "end_ms")
        if end_ms % data.HOUR_MS:
            raise ValueError("Frozen window must end on a completed UTC hour")
        declaration = _declaration(hours, end_ms)
        if _json(raw) != _json(declaration):
            raise ValueError("Saved declaration differs from requested parameters or current code; preserve the run")
        collection = _read(output / "collection.json")
    else:
        output.mkdir(parents=True, exist_ok=False)
        end_ms = time.time_ns() // 1_000_000 // data.HOUR_MS * data.HOUR_MS
        declaration = _declaration(hours, end_ms)
        _write(output / "declaration.json", declaration)
        collection = _collect(output, end_ms - hours * data.HOUR_MS, end_ms)
        _write(output / "collection.json", collection)
    if _json(declaration) != _json(_declaration(hours, end_ms)):
        raise ValueError("Research code changed during collection; preserve the run")
    reports = _reports(output, declaration, collection)
    if _json(declaration) != _json(_declaration(hours, end_ms)):
        raise ValueError("Research code changed during evaluation; preserve the run")
    summary: dict[str, object] = {
        **declaration,
        "results": reports,
        "collection_sha256": _digest(output / "collection.json"),
    }
    artifacts = [(f"pair-{index + 1}-report.json", report) for index, report in enumerate(reports)]
    artifacts.append(("summary.json", summary))
    for filename, result in artifacts:
        path = output / filename
        if replay:
            if _json(_read(path)) != _json(result):
                raise ValueError("Saved report differs from full recomputation; preserve the run")
        else:
            _write(path, result)
    return summary
