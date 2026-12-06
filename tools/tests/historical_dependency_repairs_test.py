"""Offline regression evidence for the dependency repairs in PRs #56 and #250."""

import posixpath
import tomllib
from pathlib import Path, PurePosixPath
from typing import Any

from hypothesis import given, settings
from hypothesis import strategies as st
from packaging.version import Version

FIXTURES = Path(__file__).with_name("fixtures") / "dependency_repairs"

# Floors are the releases selected by the historical repair.
LOCK_FLOORS = {
    "certifi": "2026.10.18",
    "filelock": "4.2.1",
    "msgpack": "1.2.3",
    "urllib3": "2.8.0",
}
PATH_EDGES = (
    ("glitch-collect", "glitch-data"),
    ("glitch-lab", "glitch-num"),
    ("glitch-py", "glitch-lab"),
    ("glitch-risk", "glitch-num"),
)


def snapshot(filename: str) -> dict[str, Any]:
    return tomllib.loads((FIXTURES / filename).read_text(encoding="utf-8"))


def locked_version(lock: dict[str, Any], package: str) -> Version:
    (version,) = [row["version"] for row in lock["package"] if row["name"] == package]
    return Version(version)


@settings(derandomize=True, database=None)
@given(package=st.sampled_from(tuple(LOCK_FLOORS)))
def test_historical_lock_crosses_repair_floor(package: str) -> None:
    floor = Version(LOCK_FLOORS[package])
    assert locked_version(snapshot("uv-before.toml"), package) < floor
    assert locked_version(snapshot("uv-after.toml"), package) >= floor


def declares_target_release(manifests: dict[str, Any], consumer: str, dependency: str) -> bool:
    manifest_path = PurePosixPath("crates", consumer, "Cargo.toml")
    entry = manifests[str(manifest_path)]["dependencies"][dependency]
    # Normalize the path relative to the consumer manifest, as Cargo does.
    target_path = manifest_path.parent / entry["path"] / "Cargo.toml"
    target = manifests[posixpath.normpath(target_path)]["package"]
    return bool(target["name"] == dependency and entry.get("version") == target["version"])


@settings(derandomize=True, database=None)
@given(edge=st.sampled_from(PATH_EDGES))
def test_historical_path_dependency_declares_its_target_release(edge: tuple[str, str]) -> None:
    consumer, dependency = edge
    before, after = snapshot("cargo-before.toml"), snapshot("cargo-after.toml")
    assert not declares_target_release(before, consumer, dependency)
    assert declares_target_release(after, consumer, dependency)

    manifest_path = f"crates/{consumer}/Cargo.toml"
    old_entry = before[manifest_path]["dependencies"][dependency]
    new_entry = after[manifest_path]["dependencies"][dependency]
    assert "version" not in old_entry
    assert {key: value for key, value in new_entry.items() if key != "version"} == old_entry
