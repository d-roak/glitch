import json
from hashlib import sha256
from pathlib import Path

import pytest
from glitch.models.twap_proxy_cli import main


def _inputs(tmp_path: Path) -> tuple[Path, Path, Path]:
    csv = tmp_path / "closes.csv"
    csv.write_text(
        "as_of_ms,price\n" + "".join(f"{minute * 60_000},{100 + minute % 9}\n" for minute in range(256)),
        encoding="ascii",
    )
    declaration = tmp_path / "study.json"
    declaration.write_text(
        json.dumps(
            {
                "asset": "BTC",
                "source": "synthetic",
                "first_close_ms": 14_400_000,
                "last_close_ms": 15_300_000,
                "gap_tolerance": "0.001",
                "recipe_id": "fair_value.same_close_minute_proxy@1",
                "input_sha256": sha256(csv.read_bytes()).hexdigest(),
                "source_reference": "Deterministic minute-close fixture v1",
            }
        ),
        encoding="utf-8",
    )
    return declaration, csv, tmp_path / "run"


def test_proxy_command_publishes_all_trials_and_preserves_input_identity(tmp_path: Path) -> None:
    declaration, csv, run = _inputs(tmp_path)
    assert main([str(declaration), str(csv), str(run)]) == 0

    frozen = json.loads((run / "declaration.json").read_text())
    assert frozen["input_sha256"] == sha256(csv.read_bytes()).hexdigest()
    assert frozen["source_reference"] == "Deterministic minute-close fixture v1"
    assert frozen["variants"] == ["trailing_rv_60@1", "ewma_094_seed_60@1"]
    result_file = run / "result.json"
    published = result_file.read_bytes()
    result = json.loads(published)
    assert result["status"] == "completed"
    assert result["report"]["evidence"] == "exploratory"
    assert [(row["close_ms"], row["estimator"]) for row in result["report"]["rows"]] == [
        (close, variant) for close in (14_400_000, 15_300_000) for variant in frozen["variants"]
    ]
    assert all(
        len(row["horizons"]) == 3 and isinstance(row["horizons"][0]["strike_proxy"], str)
        for row in result["report"]["rows"]
    )
    assert main([str(declaration), str(csv), str(run)]) == 1
    assert result_file.read_bytes() == published


@pytest.mark.parametrize(
    ("malformed", "expected_error"),
    [
        ("checksum", "SHA-256 does not match"),
        ("extra_column", "header must be"),
        ("non_contiguous", "contiguous"),
        ("missing", "Cannot read minute-close CSV"),
    ],
)
def test_proxy_command_records_rejected_datasets(tmp_path: Path, malformed: str, expected_error: str) -> None:
    declaration, csv, run = _inputs(tmp_path)
    if malformed == "missing":
        csv.unlink()
    elif malformed == "checksum":
        csv.write_bytes(csv.read_bytes() + b"\n")
    else:
        original = csv.read_text()
        csv.write_text(
            original.replace("as_of_ms,price", "as_of_ms,price,unknown")
            if malformed == "extra_column"
            else original.replace("60000,101\n", "")
        )
        payload = json.loads(declaration.read_text())
        payload["input_sha256"] = sha256(csv.read_bytes()).hexdigest()
        declaration.write_text(json.dumps(payload))

    assert main([str(declaration), str(csv), str(run)]) == 1
    assert (run / "declaration.json").exists()
    result = json.loads((run / "result.json").read_text())
    assert result["status"] == "rejected"
    assert expected_error in result["error"]


@pytest.mark.parametrize("replacement", ['"asset":"ETH","asset":"BTC"', '"asset":"BTC","unknown":1'])
def test_proxy_command_rejects_duplicate_and_unknown_fields(tmp_path: Path, replacement: str) -> None:
    declaration, csv, run = _inputs(tmp_path)
    declaration.write_text(declaration.read_text().replace('"asset": "BTC"', replacement))
    assert main([str(declaration), str(csv), str(run)]) == 1
    assert not run.exists()
