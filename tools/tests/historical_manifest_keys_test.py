"""A rebased crate manifest must still contain unique dependency keys."""

import tomllib
from pathlib import Path

from hypothesis import example, given, settings
from hypothesis import strategies as st

ROOT = Path(__file__).resolve().parents[2]
MANIFESTS = tuple(manifest.relative_to(ROOT).as_posix() for manifest in sorted((ROOT / "crates").glob("*/Cargo.toml")))


@settings(derandomize=True, database=None, max_examples=40)
@given(manifest=st.sampled_from(MANIFESTS))
@example(manifest="crates/glitch-lab/Cargo.toml")
def test_crate_manifest_keeps_unique_dependency_keys(manifest: str) -> None:
    with (ROOT / manifest).open("rb") as source:
        result = tomllib.load(source)
    assert isinstance(result.get("dependencies", {}), dict)
