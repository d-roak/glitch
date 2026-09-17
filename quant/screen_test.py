from __future__ import annotations

import json
from dataclasses import replace
from decimal import Decimal
from pathlib import Path

import pytest

from quant import screen
from quant.data import save_dataset
from quant.experiment import CANDIDATES, REPORT_VERSION, write_experiment
from quant.experiment_test import dataset


def test_resume_keeps_original_window_after_data_error(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    requests: list[dict[str, object]] = []

    def unavailable(**kwargs: object) -> None:
        requests.append(kwargs)
        raise ValueError("Incomplete candle coverage")

    monkeypatch.setattr(screen, "RWA_MARKETS", ("xyz:SP500",))
    monkeypatch.setattr(
        screen, "_post", lambda *args: {"collateralToken": 0, "universe": [{"name": "xyz:SP500", "szDecimals": 3}]}
    )
    monkeypatch.setattr(screen, "fetch_dataset", unavailable)
    output = tmp_path / "run"
    first = screen.screen_rwa(output, hours=500)
    second = screen.screen_rwa(output, hours=500, resume=True)
    assert first == second
    assert requests[0] == requests[1]


def test_refuses_to_overwrite_a_run(tmp_path: Path) -> None:
    with pytest.raises(FileExistsError):
        screen.screen_rwa(tmp_path)


def test_resume_rejects_changed_candidates(tmp_path: Path) -> None:
    saved_run(tmp_path)
    path = tmp_path / "declaration.json"
    declaration = json.loads(path.read_text())
    declaration["candidates"] = ["changed"]
    path.write_text(json.dumps(declaration))
    with pytest.raises(ValueError, match="declaration"):
        screen.screen_rwa(tmp_path, hours=600, resume=True)


def saved_run(root: Path) -> Path:
    declaration = {
        "report_schema_version": REPORT_VERSION,
        "network": "mainnet",
        "coins": list(screen.RWA_MARKETS),
        "start_ms": 0,
        "end_ms": 600 * 3600000,
        "candidates": list(CANDIDATES),
        "fee_bps_per_fill": "9",
        "fee_stress_bps_per_fill": "27",
        "slippage_bps_per_fill": "2",
        "stress_slippage_bps_per_fill": "10",
        "exposure_fraction": "0.25",
        "initial_usdc_per_independent_experiment": "100",
        "min_entry_notional_usdc": "10",
    }
    (root / "declaration.json").write_text(json.dumps(declaration))
    (root / "metadata.json").write_text(
        json.dumps({"collateralToken": 0, "universe": [{"name": "xyz:GOLD", "szDecimals": 3}]})
    )
    path = root / "xyz-GOLD-dataset.json"
    save_dataset(replace(dataset(), coin="xyz:GOLD"), path)
    report = root / "xyz-GOLD-report.json"
    write_experiment(path, report, sz_decimals=3, fee_bps=Decimal(9))
    (root / "summary.json").write_text("previous summary\n")
    return report


@pytest.mark.parametrize(
    "key,value",
    [
        ("schema_version", 1),
        ("network", "testnet"),
        ("sz_decimals", 4),
        ("initial_usdc", "1000"),
        ("exposure_fraction", "0.9"),
        ("slippage_bps_per_fill", "0"),
        ("stress_slippage_bps_per_fill", "2"),
        ("fee_stress_bps_per_fill", "9"),
        ("min_entry_notional_usdc", "0"),
        ("live_eligible", True),
        ("unexpected_field", "typo"),
        ("holdout", {"return_pct": "99"}),
    ],
)
def test_resume_rejects_changed_cached_report_without_overwriting(tmp_path: Path, key: str, value: object) -> None:
    path = saved_run(tmp_path)
    report = json.loads(path.read_text())
    report[key] = value
    path.write_text(json.dumps(report))
    before = path.read_bytes()
    with pytest.raises(ValueError, match="report"):
        screen.screen_rwa(tmp_path, hours=600, resume=True)
    assert path.read_bytes() == before
    assert (tmp_path / "summary.json").read_text() == "previous summary\n"


def test_resume_preserves_valid_report_and_returns_fee_stress(tmp_path: Path) -> None:
    path = saved_run(tmp_path)
    before = path.read_bytes()
    summary = screen.screen_rwa(tmp_path, hours=600, resume=True)
    results = summary["results"]
    assert isinstance(results, list) and "fee_stressed_holdout" in results[0]
    assert path.read_bytes() == before


def test_resume_rejects_legacy_declaration_without_relabeling(tmp_path: Path) -> None:
    saved_run(tmp_path)
    path = tmp_path / "declaration.json"
    declaration = json.loads(path.read_text())
    del declaration["report_schema_version"]
    path.write_text(json.dumps(declaration))
    with pytest.raises(ValueError, match="historical.*new directory"):
        screen.screen_rwa(tmp_path, hours=600, resume=True)
    assert (tmp_path / "summary.json").read_text() == "previous summary\n"


def test_resume_rejects_noninteger_declaration_version(tmp_path: Path) -> None:
    saved_run(tmp_path)
    path = tmp_path / "declaration.json"
    declaration = json.loads(path.read_text())
    declaration["report_schema_version"] = 2.0
    path.write_text(json.dumps(declaration))
    with pytest.raises(ValueError, match="declaration"):
        screen.screen_rwa(tmp_path, hours=600, resume=True)


@pytest.mark.parametrize("version", [1, 2])
def test_resume_preserves_reports_with_historical_terminal_policy(tmp_path: Path, version: int) -> None:
    report = saved_run(tmp_path)
    path = tmp_path / "declaration.json"
    declaration = json.loads(path.read_text())
    declaration["report_schema_version"] = version
    path.write_text(json.dumps(declaration))
    original = {file: file.read_bytes() for file in (path, report, tmp_path / "summary.json")}
    with pytest.raises(ValueError, match="historical.*new directory"):
        screen.screen_rwa(tmp_path, hours=600, resume=True)
    assert {file: file.read_bytes() for file in original} == original


@pytest.mark.parametrize("collateral", [False, 0.0, "0", None, 1])
def test_rejects_noninteger_or_non_usdc_collateral(tmp_path: Path, collateral: object) -> None:
    saved_run(tmp_path)
    path = tmp_path / "metadata.json"
    metadata = json.loads(path.read_text())
    metadata["collateralToken"] = collateral
    path.write_text(json.dumps(metadata))
    with pytest.raises(ValueError, match="USDC"):
        screen.screen_rwa(tmp_path, hours=600, resume=True)
