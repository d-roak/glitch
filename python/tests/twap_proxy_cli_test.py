import json
from decimal import Decimal
from hashlib import sha256
from math import erfc, sqrt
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
    assert "point_probability" not in result["report"]["rows"][0]["horizons"][0]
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


def _candle_inputs(tmp_path: Path) -> tuple[Path, Path, Path, list[dict[str, object]]]:
    declaration, _, run = _inputs(tmp_path)
    candles = [
        {
            "t": minute * 60_000,
            "T": (minute + 1) * 60_000 - 1,
            "s": "BTC",
            "i": "1m",
            "o": "100",
            "h": "108",
            "l": "100",
            "c": str(100 + (minute + 1) % 9),
            "v": "1",
            "n": 1,
        }
        for minute in range(255)
    ]
    return declaration, tmp_path / "response.json", run, candles


def _write_candles(declaration: Path, raw: Path, candles: list[dict[str, object]]) -> None:
    raw.write_text(json.dumps(candles))
    payload = json.loads(declaration.read_text())
    payload.update(
        source="hyperliquid_settlement_proxy",
        input_format="hyperliquid_candle_snapshot_1m",
        retrieved_at_ms=15_300_000,
        input_sha256=sha256(raw.read_bytes()).hexdigest(),
    )
    declaration.write_text(json.dumps(payload))


def test_raw_snapshot_replay_preserves_close_boundaries_and_proxy_provenance(tmp_path: Path) -> None:
    declaration, raw, run, candles = _candle_inputs(tmp_path)
    payload = json.loads(declaration.read_text())
    payload.update(first_close_ms=15_300_000, last_close_ms=15_300_000)
    declaration.write_text(json.dumps(payload))
    _write_candles(declaration, raw, candles)

    assert main([str(declaration), str(raw), str(run)]) == 0
    frozen = json.loads((run / "declaration.json").read_text())
    assert frozen["input_format"] == "hyperliquid_candle_snapshot_1m"
    assert frozen["retrieved_at_ms"] == 15_300_000
    assert frozen["input_sha256"] == sha256(raw.read_bytes()).hexdigest()
    report = json.loads((run / "result.json").read_text())["report"]
    assert report["evidence"] == "exploratory"
    assert report["declaration"]["source"] == "hyperliquid_settlement_proxy"
    assert len(report["rows"]) == 2
    for row in report["rows"]:
        assert row["as_of_ms"] == 15_000_000
        assert row["terminal_proxy"] == "103"
        assert [horizon["strike_proxy"] for horizon in row["horizons"]] == ["107", "106", "106"]
        assert row["horizons"][0]["brier"] == "0.25"


@pytest.mark.parametrize(
    ("updates", "expected_error"),
    [
        ({"s": "ETH"}, "asset"),
        ({"i": "5m"}, "interval"),
        ({"T": 15_300_000}, "window"),
        ({"t": 15_300_000, "T": 15_359_999}, "retrieval"),
        ({"t": 15_180_000, "T": 15_239_999}, "contiguous"),
        ({"unexpected": True}, "fields"),
        ({"c": "109"}, "OHLC"),
        ({"v": "0"}, "volume"),
    ],
)
def test_raw_snapshot_rejects_bad_candle_and_records_failure(
    tmp_path: Path, updates: dict[str, object], expected_error: str
) -> None:
    declaration, raw, run, candles = _candle_inputs(tmp_path)
    candles[-1].update(updates)
    _write_candles(declaration, raw, candles)

    assert main([str(declaration), str(raw), str(run)]) == 1
    result = json.loads((run / "result.json").read_text())
    assert result["status"] == "rejected"
    assert expected_error in result["error"]


@pytest.mark.parametrize(
    "updates",
    [
        {"source": "synthetic"},
        {"retrieved_at_ms": True},
        {"retrieved_at_ms": None},
        {"input_format": "unknown"},
    ],
)
def test_raw_snapshot_requires_explicit_proxy_provenance(tmp_path: Path, updates: dict[str, object]) -> None:
    declaration, raw, run, candles = _candle_inputs(tmp_path)
    _write_candles(declaration, raw, candles)
    payload = json.loads(declaration.read_text())
    payload.update(updates)
    declaration.write_text(json.dumps(payload))

    assert main([str(declaration), str(raw), str(run)]) == 1
    assert not run.exists()


def test_paired_recipe_scores_controls_on_the_same_rows(tmp_path: Path) -> None:
    declaration, csv, run = _inputs(tmp_path)
    payload = json.loads(declaration.read_text())
    payload["recipe_id"] = "fair_value.same_close_minute_proxy@2"
    declaration.write_text(json.dumps(payload))

    assert main([str(declaration), str(csv), str(run)]) == 0
    frozen = json.loads((run / "declaration.json").read_text())
    rows = json.loads((run / "result.json").read_text())["report"]["rows"]
    assert frozen["recipe_id"] == payload["recipe_id"]
    assert len(rows) == 4
    first = rows[0]
    assert [horizon["minutes"] for horizon in first["horizons"]] == [5, 15, 240]
    assert first["horizons"][0]["point_probability"] == "0.5"
    assert first["horizons"][0]["point_brier"] == "0.25"
    horizon = first["horizons"][1]
    sigma = sqrt(sum(((m % 9) - ((m - 1) % 9)) ** 2 for m in range(176, 236)) / 3600)
    displacement = (235 % 9) - (225 % 9)
    expected_point = 0.5 * erfc(-displacement / (sigma * sqrt(2 * 300)))
    assert float(horizon["point_probability"]) == pytest.approx(expected_point)
    assert horizon["probability"] != horizon["point_probability"]
    for row in rows:
        for horizon in row["horizons"]:
            assert horizon["constant_probability"] == "0.5"
            assert horizon["constant_brier"] == "0.25"
            assert Decimal(horizon["point_brier"]) == (Decimal(horizon["point_probability"]) - int(horizon["up"])) ** 2


def test_paired_recipe_keeps_unavailable_model_rows_and_rejected_inputs(tmp_path: Path) -> None:
    declaration, csv, run = _inputs(tmp_path)
    csv.write_text("as_of_ms,price\n" + "".join(f"{minute * 60_000},100\n" for minute in range(256)))
    payload = json.loads(declaration.read_text())
    payload.update(recipe_id="fair_value.same_close_minute_proxy@2", input_sha256=sha256(csv.read_bytes()).hexdigest())
    declaration.write_text(json.dumps(payload))

    assert main([str(declaration), str(csv), str(run)]) == 0
    rows = json.loads((run / "result.json").read_text())["report"]["rows"]
    assert len(rows) == 4
    for row in rows:
        assert row["error"] == "volatility unavailable"
        for horizon in row["horizons"]:
            assert horizon["brier"] is None
            assert horizon["point_brier"] is None
            assert horizon["constant_brier"] == "0.25"

    csv.write_bytes(csv.read_bytes() + b"\n")
    rejected = tmp_path / "rejected"
    assert main([str(declaration), str(csv), str(rejected)]) == 1
    assert json.loads((rejected / "result.json").read_text())["status"] == "rejected"


def test_summary_recipe_is_frozen_and_archived_by_cli(tmp_path: Path) -> None:
    declaration, csv, run = _inputs(tmp_path)
    payload = json.loads(declaration.read_text())
    payload["recipe_id"] = "fair_value.same_close_minute_proxy@3"
    declaration.write_text(json.dumps(payload))

    assert main([str(declaration), str(csv), str(run)]) == 0
    report = json.loads((run / "result.json").read_text())["report"]
    assert report["declaration"]["recipe_id"] == payload["recipe_id"]
    assert [cell["minutes"] for cell in report["summaries"]] == [5, 15, 240] * 2
    assert len(report["rows"]) == 4
