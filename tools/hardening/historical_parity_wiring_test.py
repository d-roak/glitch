"""Historical checks for the parity workspace and its retired Python runner."""

import os
import subprocess
import sys
import tomllib
from pathlib import Path
from tempfile import TemporaryDirectory

from hypothesis import example, given, settings
from hypothesis import strategies as st

ROOT = Path(os.environ["GLITCH_HISTORICAL_ROOT"])


def read_toml(path: str) -> dict[str, object]:
    return tomllib.loads((ROOT / path).read_text(encoding="utf-8"))


@settings(derandomize=True, database=None)
@given(path=st.sampled_from(("Cargo.toml", "Cargo.lock")))
@example(path="Cargo.toml")
def test_parity_workspace_does_not_enter_the_binding_source_build(path: str) -> None:
    root = read_toml(path)
    parity_directory = "crates/glitch-parity"
    parity = read_toml(f"{parity_directory}/{path}")
    if path == "Cargo.toml":
        workspace = root["workspace"]
        assert isinstance(workspace, dict)
        assert parity_directory in workspace.get("exclude", ())
        assert "workspace" in parity
    else:
        root_packages = root["package"]
        parity_packages = parity["package"]
        assert isinstance(root_packages, list)
        assert isinstance(parity_packages, list)
        assert "glitch-parity" not in {package["name"] for package in root_packages}
        assert "glitch-parity" in {package["name"] for package in parity_packages}


@settings(derandomize=True, database=None, max_examples=8, deadline=None)
@given(stem=st.from_regex(r"case_[a-z]{1,6}", fullmatch=True))
@example(stem="case_a")
def test_python_parity_tests_participate_in_default_discovery(stem: str) -> None:
    with TemporaryDirectory() as working_dir:
        root = Path(working_dir)
        (root / "pyproject.toml").write_bytes((ROOT / "pyproject.toml").read_bytes())
        for directory in ("tools/parity", "python/tests"):
            (root / directory).mkdir(parents=True)
        for directory, name in (("tools/parity", stem), ("python/tests", "control")):
            (root / directory / f"{name}_test.py").write_text("def test_probe():\n    pass\n", encoding="utf-8")
        collected = subprocess.run(
            [sys.executable, "-I", "-m", "pytest", "--collect-only", "-q"],
            cwd=root,
            env={},
            capture_output=True,
            text=True,
            check=False,
        )
        assert collected.returncode == 0, collected.stderr
        assert "python/tests/control_test.py::test_probe" in collected.stdout
        assert f"tools/parity/{stem}_test.py::test_probe" in collected.stdout
