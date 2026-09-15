"""Predeclared RWA paper screen with an immutable run directory."""

from __future__ import annotations

import hashlib
import json
import time
from decimal import Decimal
from pathlib import Path
from urllib.error import URLError

from quant.data import HOUR_MS, _integer, _list, _object, _post, fetch_dataset, load_dataset, save_dataset
from quant.experiment import CANDIDATES, write_experiment

RWA_MARKETS = ("xyz:GOLD", "xyz:SILVER", "xyz:CL", "xyz:COPPER", "xyz:SP500", "xyz:XYZ100", "xyz:NVDA", "xyz:TSLA")


def screen_rwa(output: Path, *, hours: int = 4800, resume: bool = False) -> dict[str, object]:
    if type(hours) is not int or not 500 <= hours <= 4800:
        raise ValueError("hours must be an integer between 500 and 4800")
    if not resume:
        output.mkdir(parents=True, exist_ok=False)
    end_ms = time.time_ns() // 1_000_000 // HOUR_MS * HOUR_MS
    start_ms = end_ms - hours * HOUR_MS
    declaration = {
        "network": "mainnet",
        "coins": list(RWA_MARKETS),
        "start_ms": start_ms,
        "end_ms": end_ms,
        "candidates": list(CANDIDATES),
        "fee_bps_per_fill": "9",
        "exposure_fraction": "0.25",
        "initial_usdc_per_independent_experiment": "100",
    }
    if resume:
        original = _object(json.loads((output / "declaration.json").read_text()), " ".join(declaration))
        start_ms, end_ms = _integer(original["start_ms"], "start_ms"), _integer(original["end_ms"], "end_ms")
        declaration["start_ms"], declaration["end_ms"] = start_ms, end_ms
        if original != declaration or end_ms - start_ms != hours * HOUR_MS:
            raise ValueError("Saved screen declaration differs from the requested experiment")
        meta = json.loads((output / "metadata.json").read_text())
    else:
        (output / "declaration.json").write_text(json.dumps(declaration, indent=2) + "\n")
        meta = _post("mainnet", {"type": "meta", "dex": "xyz"})
    if not isinstance(meta, dict) or meta.get("collateralToken") != 0:
        raise ValueError("Expected USDC-collateralized xyz perpetual metadata")
    if not resume:
        (output / "metadata.json").write_text(json.dumps(meta, indent=2) + "\n")
    precision: dict[str, int] = {}
    for asset in _list(meta.get("universe")):
        if not isinstance(asset, dict) or not isinstance(asset.get("name"), str):
            raise ValueError("Malformed asset metadata")
        if not asset.get("isDelisted", False):
            precision[asset["name"]] = _integer(asset.get("szDecimals"), "szDecimals")
    results: list[dict[str, object]] = []
    for coin in RWA_MARKETS:
        stem = coin.replace(":", "-")
        if coin not in precision:
            results.append({"coin": coin, "status": "untestable", "reason": "Not an active listed market"})
            continue
        try:
            path = output / f"{stem}-dataset.json"
            report_path = output / f"{stem}-report.json"
            if resume and report_path.exists():
                report = json.loads(report_path.read_text())
                if (
                    report["dataset_sha256"] != hashlib.sha256(path.read_bytes()).hexdigest()
                    or report["coin"] != coin
                    or report["range_ms"] != [start_ms, end_ms]
                    or report["fee_bps_per_fill"] != "9"
                    or report["candidate_universe"] != list(CANDIDATES)
                ):
                    raise ValueError("Saved report does not match frozen inputs")
            else:
                if resume and path.exists():
                    dataset = load_dataset(path)
                    if dataset.coin != coin or [dataset.start_ms, dataset.end_ms] != [start_ms, end_ms]:
                        raise ValueError("Saved dataset does not match frozen window")
                else:
                    dataset = fetch_dataset(
                        network="mainnet", coin=coin, interval="1h", start_ms=start_ms, end_ms=end_ms
                    )
                    save_dataset(dataset, path)
                report = write_experiment(path, report_path, sz_decimals=precision[coin], fee_bps=Decimal("9"))
            results.append(
                {
                    "coin": coin,
                    "status": report["decision"],
                    "selected_candidate": report["selected_candidate"],
                    "holdout": report["holdout"],
                    "stressed_holdout": report["stressed_holdout"],
                    "reasons": report["reasons"],
                }
            )
        except (ValueError, URLError, TimeoutError) as error:
            results.append({"coin": coin, "status": "untestable", "reason": str(error)})
    summary: dict[str, object] = {**declaration, "results": results, "live_eligible": False}
    (output / "summary.json").write_text(json.dumps(summary, indent=2, allow_nan=False) + "\n")
    return summary
