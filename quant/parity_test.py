import json
from pathlib import Path

import pytest

from quant.cli import main
from quant.parity import load_stages

ROOT = Path(__file__).resolve().parents[1]


def test_checkout_registry_covers_golden_modules() -> None:
    manifest = json.loads((ROOT / "golden/MANIFEST.json").read_text())
    stages = load_stages(ROOT)
    assert set(stages) == {case["module"] for case in manifest}
    assert all(stage.stage == "python-authoritative" for stage in stages.values())


def test_report_blocks_without_cutover_evidence(capsys: pytest.CaptureFixture[str]) -> None:
    assert main(["parity", "report", "polymarket", "--root", str(ROOT)]) == 2
    report = json.loads(capsys.readouterr().out)
    assert report["ready"] is False
    assert report["checks"]["zero_diffs"] == "missing"
    assert report["checks"]["owner_comment"] == "missing"


@pytest.mark.parametrize(
    ("stage", "golden", "mapping", "message"),
    [
        ("python-authoritative", "paper/missing.json", "golden:paper/fixture.json", "golden references"),
        ("python-authoritative", "paper/fixture.json", "golden:paper/missing.json", "invalid mapping"),
        ("rust-authoritative", "paper/fixture.json", "golden:paper/fixture.json", "cut-over evidence"),
        ("retired", "paper/fixture.json", "golden:paper/fixture.json", "cut-over evidence"),
    ],
)
def test_rejects_unverified_registry(tmp_path: Path, stage: str, golden: str, mapping: str, message: str) -> None:
    (tmp_path / "parity").mkdir()
    (tmp_path / "golden").mkdir()
    (tmp_path / "golden/MANIFEST.json").write_text('[{"module":"paper","file":"paper/fixture.json"}]')
    (tmp_path / "parity/test-map.json").write_text(json.dumps({"paper": {"paper_test.py::test_fee": mapping}}))
    (tmp_path / "parity/stages.toml").write_text(
        f'[modules.paper]\nstage = "{stage}"\nfrozen_since = ""\ngolden = ["{golden}"]\n'
    )
    with pytest.raises(ValueError, match=message):
        load_stages(tmp_path)


@pytest.mark.parametrize("command", ["research-polymarket", "daily-baseline"])
def test_explicit_shadow_request_stops_before_writing(
    command: str, tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setenv("GLITCH_SHADOW", "1")
    path = tmp_path / "output"
    args = (
        ["--output", str(path)]
        if command == "research-polymarket"
        else ["--journal", str(path), "--network", "mainnet", "--account-address", "0x" + "0" * 40]
    )
    assert main([command, *args]) == 2
    assert "Shadow mode is unavailable" in capsys.readouterr().err
    assert not list(tmp_path.iterdir())
