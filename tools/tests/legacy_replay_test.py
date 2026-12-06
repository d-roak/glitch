"""Offline regression tests for the frozen replay boundary."""

import hashlib
import json
import os
import shutil
import sqlite3
import subprocess
import sys
import time
from decimal import Decimal
from pathlib import Path

from quant.data import HOUR_MS, INTERVAL_MS, Candle, Dataset, Funding, save_dataset
from quant.ema_vwap import DAY, run_study

LEGACY = Path(__file__).resolve().parents[2] / "legacy"


def replay(legacy: Path, study: Path) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, "-I", "-S", "-B", str(legacy / "replay_shim.py"), str(study), "--offline"],
        capture_output=True,
        text=True,
        check=False,
    )


def test_replays_costed_report_and_rejects_modified_result(tmp_path: Path) -> None:
    end = time.time_ns() // 1_000_000 // DAY * DAY
    start = end - 10 * DAY
    step = INTERVAL_MS["3m"]
    bars = []
    for index, timestamp in enumerate(range(start, end, step)):
        mark = Decimal(80000 + (index % 20) * 50)
        bars.append(Candle(timestamp, timestamp + step, mark, mark, mark, mark, Decimal(1), 1))
    cache, study = tmp_path / "cache.json", tmp_path / "study"
    save_dataset(
        Dataset(
            "mainnet",
            "BTC",
            "3m",
            start,
            end,
            end,
            tuple(bars),
            tuple(Funding(t, Decimal(".00001"), Decimal(0)) for t in range(start, end, HOUR_MS)),
        ),
        cache,
    )
    run_study(study, cache=cache)
    original = {path.name: path.read_bytes() for path in study.iterdir()}
    result = replay(LEGACY, study)
    assert result.returncode == 0, result.stderr
    report = json.loads(original["report.json"])
    assert Decimal(report["holdout"]["fees_usdc"]) > 0
    assert Decimal(report["holdout"]["funding_paid_usdc"]) != 0
    assert report["live_eligible"] is False
    assert {path.name: path.read_bytes() for path in study.iterdir()} == original

    binary = os.environ.get("GLITCH_LAB_TEST_BIN")
    if binary:
        shutil.copytree(LEGACY, tmp_path / "legacy", ignore=shutil.ignore_patterns(".venv", "__pycache__"))
        command = [str(Path(binary).resolve()), "replay-legacy", str(study)]
        run = subprocess.run(command, cwd=tmp_path, capture_output=True, text=True, check=False)
        assert run.returncode == 0, run.stderr
        (study / "report.json").write_bytes(original["report.json"] + b" ")
        run = subprocess.run(command, cwd=tmp_path, capture_output=True, text=True, check=False)
        assert run.returncode != 0
        assert "Replay mismatch: report.json" in run.stderr
        with sqlite3.connect(tmp_path / "legacy-replays.sqlite3") as db:
            events = [json.loads(row[0]) for row in db.execute("SELECT payload_json FROM run_events ORDER BY id")]
        assert [event["result"] for event in events] == ["matched", "failed"]
        assert all(event["live_eligible"] is False for event in events)

    (study / "report.json").write_bytes(original["report.json"] + b" ")
    result = replay(LEGACY, study)
    assert result.returncode != 0
    assert "Replay mismatch: report.json" in result.stderr


def test_tampered_source_fails_before_import(tmp_path: Path) -> None:
    legacy, study = tmp_path / "legacy", tmp_path / "study"
    shutil.copytree(LEGACY, legacy, ignore=shutil.ignore_patterns(".venv", "__pycache__"))
    study.mkdir()
    (study / "declaration.json").write_text(json.dumps({"code_sha256": {"ema_vwap.py": "0" * 64}}))
    (legacy / "quant/ema_vwap.py").write_text('raise RuntimeError("imported tampered source")\n')
    result = replay(legacy, study)
    assert result.returncode != 0
    assert "Frozen SHA-256 mismatch: quant/ema_vwap.py" in result.stderr
    assert "imported tampered source" not in result.stderr


def test_offline_guard_blocks_sockets_and_execution_imports() -> None:
    script = """
import runpy
import socket
import sys
from pathlib import Path

shim = runpy.run_path(sys.argv[1])
sys.addaudithook(shim["offline_guard"])
sys.path.insert(0, str(Path(sys.argv[1]).parent))
try:
    socket.socket()
except PermissionError:
    pass
else:
    raise AssertionError("socket construction permitted")
try:
    import quant.execution
except ImportError as error:
    assert "disabled during replay" in str(error)
else:
    raise AssertionError("execution import permitted")
"""
    result = subprocess.run(
        [sys.executable, "-I", "-S", "-B", "-c", script, str(LEGACY / "replay_shim.py")],
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 0, result.stderr


def test_legacy_project_files_match_snapshot() -> None:
    manifest = dict(
        (name, digest)
        for digest, name in (line.split("  ", 1) for line in (LEGACY / "MANIFEST.sha256").read_text().splitlines())
    )
    for name in ("pyproject.toml", "uv.lock"):
        assert hashlib.sha256((LEGACY / name).read_bytes()).hexdigest() == manifest[name]
