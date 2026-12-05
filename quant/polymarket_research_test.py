from __future__ import annotations

import json
from pathlib import Path

import pytest

from quant.polymarket_research import run_scenarios


def test_scenarios_label_assumptions_and_cover_assets_and_timeframes(tmp_path: Path) -> None:
    target = tmp_path / "scenarios.json"
    result = run_scenarios(target)
    assert result["evidence"] == "synthetic_accounting_only"
    assert result["live_eligible"] is False
    assert result["observed_market_opportunities"] is None
    assert result["realized_pnl"] is None
    assert result["assets"] == ["BTC", "ETH", "SOL"]
    assert result["intervals_seconds"] == [300, 900, 3600, 14400]
    assert json.loads(target.read_text()) == result
    rows = result["cases"]
    assert isinstance(rows, list)
    assert len(rows) == 180
    assert {row["regime"]["fee_rate"] for row in rows} == {"0.01", "0.05", "0.07"}
    assert all(row["checks_passed"] for row in rows)
    assert {row["kind"] for row in rows} == {
        "fee_sensitive_gap",
        "complete_set_discount",
        "ordered_thresholds",
        "basis_probability",
        "equal_clip_ladder",
    }


def test_scenarios_are_deterministic_and_offline(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    def forbidden(*args: object, **kwargs: object) -> None:
        raise AssertionError("Offline scenarios must not access the network or credentials")

    class NoCredentials(dict[str, str]):
        def __getitem__(self, key: str) -> str:
            raise AssertionError("Offline scenarios must not read credentials")

    monkeypatch.setattr("socket.create_connection", forbidden)
    monkeypatch.setattr("os.environ", NoCredentials())
    assert run_scenarios(tmp_path / "a.json") == run_scenarios(tmp_path / "b.json")


def test_existing_output_is_preserved(tmp_path: Path) -> None:
    target = tmp_path / "existing.json"
    target.write_text("keep")
    with pytest.raises(ValueError, match="new file"):
        run_scenarios(target)
    assert target.read_text() == "keep"


def test_missing_parent_and_symlink_output_are_rejected(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="new file"):
        run_scenarios(tmp_path / "missing" / "result.json")
    link = tmp_path / "alias"
    link.symlink_to(tmp_path, target_is_directory=True)
    with pytest.raises(ValueError, match="symlink"):
        run_scenarios(link / "result.json")


def test_cli_runs_offline_scenarios(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    from quant.cli import main

    assert main(["research-polymarket", "--output", str(tmp_path / "report.json")]) == 0
    assert "synthetic" in capsys.readouterr().out


def test_report_rejects_stale_sources_and_unknown_fields(tmp_path: Path) -> None:
    from quant.polymarket_research import validate_scenario_report

    report = run_scenarios(tmp_path / "scenarios.json")
    validate_scenario_report(report)
    with pytest.raises(ValueError, match="schema or source"):
        validate_scenario_report({**report, "unexpected": True})
    with pytest.raises(ValueError, match="schema or source"):
        validate_scenario_report({**report, "source_sha256": {}})
