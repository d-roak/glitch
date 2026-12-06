from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

import pytest

from quant.cli import main

_GUARD = """
import sys

def guard(event, args):
    if event.startswith("socket."):
        raise AssertionError(f"Network operation attempted: {event}")
    if event == "import" and args[0] in {"quant.wallet", "quant.execution", "quant.config"}:
        raise AssertionError(f"Forbidden module imported: {args[0]}")

sys.addaudithook(guard)
"""


def test_lab_entrypoint_offline(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    # Each invocation uses a fresh interpreter so the import guard also covers startup.

    def invoke(*args: str) -> subprocess.CompletedProcess[str]:
        code = _GUARD + "\nfrom quant.lab_cli import main\nraise SystemExit(main(sys.argv[1:]))"
        return subprocess.run([sys.executable, "-c", code, *args], env={}, capture_output=True, text=True, check=False)

    for help_args in (("--help",), ("research-polymarket", "--help")):
        result = invoke(*help_args)
        assert result.returncode == 0, result.stderr
        assert "usage: glitch-lab" in result.stdout

    output = tmp_path / "synthetic.json"
    args = ("research-polymarket", "--output", str(output))
    reject = invoke(*args, "--unknown")
    assert reject.returncode == 2
    assert reject.stdout == ""
    assert not output.exists()

    result = invoke(*args)
    assert result.returncode == 0, result.stderr
    artifact = output.read_bytes()
    report = json.loads(artifact)
    assert report["checks_passed"] is True
    assert report["live_eligible"] is False
    output.unlink()
    assert main(args) == result.returncode
    assert capsys.readouterr().out == result.stdout
    assert output.read_bytes() == artifact


def test_native_catalog_golden_matches_legacy(capsys: pytest.CaptureFixture[str]) -> None:
    assert main(["strategies"]) == 0
    golden = Path(__file__).resolve().parents[1] / "crates/glitch-cli/tests/fixtures/strategies.json"
    assert capsys.readouterr().out.encode() == golden.read_bytes()
