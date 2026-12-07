"""Regression coverage for lock and manifest repairs in historical CI."""

import tomllib
from pathlib import Path

from hypothesis import given, settings
from hypothesis import strategies as st
from packaging.version import Version

ROOT = Path(__file__).resolve().parents[2]
HISTORICAL_LOCK_FLOORS = (
    ("certifi", "2026.10.18"),
    ("filelock", "4.2.1"),
    ("msgpack", "1.2.3"),
    ("urllib3", "2.8.0"),
)
HISTORICAL_PATH_DEPENDENCIES = (
    ("glitch-cli", "glitch-engine"),
    ("glitch-collect", "glitch-data"),
    ("glitch-data", "glitch-canon"),
    ("glitch-data", "glitch-polymarket"),
    ("glitch-exec-hl", "glitch-num"),
    ("glitch-exec-hl", "glitch-risk"),
    ("glitch-journal", "glitch-num"),
    ("glitch-lab", "glitch-num"),
    ("glitch-py", "glitch-lab"),
    ("glitch-risk", "glitch-num"),
)


@settings(derandomize=True, database=None)
@given(requirement=st.sampled_from(HISTORICAL_LOCK_FLOORS))
def test_locked_versions_preserve_historical_ci_repairs(requirement: tuple[str, str]) -> None:
    name, minimum = requirement
    lock = tomllib.loads((ROOT / "uv.lock").read_text(encoding="utf-8"))
    for package in lock["package"]:
        if package["name"] == name:
            assert Version(package["version"]) >= Version(minimum)


@settings(derandomize=True, database=None)
@given(edge=st.sampled_from(HISTORICAL_PATH_DEPENDENCIES))
def test_historical_cargo_path_dependencies_have_version_constraints(edge: tuple[str, str]) -> None:
    crate, dependency = edge
    manifest = ROOT / "crates" / crate / "Cargo.toml"
    if not manifest.exists():
        return
    local_dependencies = tomllib.loads(manifest.read_text(encoding="utf-8")).get("dependencies", {})
    spec = local_dependencies.get(dependency)
    if isinstance(spec, dict) and spec.get("workspace"):
        workspace = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]
        spec = workspace["dependencies"][dependency]
    if isinstance(spec, dict) and "path" in spec:
        assert spec.get("version"), f"{crate} -> {dependency} is an unversioned path dependency"
