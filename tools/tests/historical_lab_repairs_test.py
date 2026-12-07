"""Installed CLI boundary regressions, with opt-in historical replay."""

import json
import os
import subprocess
import sys
from pathlib import Path
from string import ascii_lowercase
from tempfile import TemporaryDirectory

from hypothesis import given, settings
from hypothesis import strategies as st

CLI_SOURCE = os.environ.get("GLITCH_CLI_SOURCE")
_RUN_CLI = """
import sys
from pathlib import Path

class WheelBoundary:
    def find_spec(self, fullname, path=None, target=None):
        if fullname == "quant" or fullname.startswith("quant."):
            raise AssertionError(f"CLI imported checkout-only code: {fullname}")

def offline(event, args):
    if event.startswith("socket."):
        raise AssertionError(f"CLI attempted network access: {event}")

sys.meta_path.insert(0, WheelBoundary())
sys.addaudithook(offline)
source_path = sys.argv.pop(1)
if source_path:
    source = Path(source_path)
    namespace = {"__name__": "glitch.lab.cli", "__package__": "glitch.lab"}
    exec(compile(source.read_bytes(), str(source), "exec"), namespace)
    main = namespace["main"]
else:
    from glitch.lab.cli import main

raise SystemExit(main())
"""
PATH_NAMES = st.text(alphabet=ascii_lowercase + " _-", min_size=1, max_size=24)


def invoke_cli(directory: Path, *args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, "-I", "-c", _RUN_CLI, str(Path(CLI_SOURCE).resolve()) if CLI_SOURCE else "", *args],
        cwd=directory,
        env={},
        capture_output=True,
        text=True,
        timeout=15,
        check=False,
    )


@settings(derandomize=True, database=None, max_examples=12)
@given(name=PATH_NAMES)
def test_wheel_cli_runs_synthetic_scenarios_without_checkout(name: str) -> None:
    with TemporaryDirectory() as directory:
        root = Path(directory)
        output = root / f"{name}.json"
        result = invoke_cli(root, "research-polymarket", "--output", str(output))
        assert result.returncode == 0, result.stderr
        report = json.loads(output.read_bytes())
        assert report["checks_passed"] is True
        assert report["live_eligible"] is False


@settings(derandomize=True, database=None, max_examples=12)
@given(name=PATH_NAMES)
def test_wheel_cli_rejects_checkout_parity_without_importing_it(name: str) -> None:
    with TemporaryDirectory() as directory:
        root = Path(directory)
        result = invoke_cli(root, "batch-parity", f"{name}.toml", "cache", "destination")
        assert result.returncode == 2, result.stderr
        assert result.stderr.startswith("glitch-lab:")
        assert "Usage: glitch-lab" in result.stderr
        assert not list(root.iterdir())
