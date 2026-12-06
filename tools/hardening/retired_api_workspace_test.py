"""Opt-in replay of the retired API Docker build context."""

import os
import re
import tomllib
from pathlib import Path

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

HISTORICAL_ROOT = os.environ.get("GLITCH_HISTORICAL_ROOT")
pytestmark = pytest.mark.skipif(HISTORICAL_ROOT is None, reason="requires an exported historical checkout")


@settings(derandomize=True, database=None)
@given(stage=st.sampled_from(("planner", "builder")))
def test_retired_docker_api_stages_select_a_complete_public_workspace(stage: str) -> None:
    assert HISTORICAL_ROOT is not None
    root = Path(HISTORICAL_ROOT)
    dockerfile = (root / "infra/docker/api.Dockerfile").read_text(encoding="utf-8")
    sections = re.split(r"^FROM [^ ]+ AS (\w+)\s*$", dockerfile, flags=re.MULTILINE)
    stages = dict(zip(sections[1::2], sections[2::2], strict=True))
    copy_manifest = re.search(r"^COPY ([^ ]+) Cargo\.toml$", stages[stage], flags=re.MULTILINE)
    manifest = root / (copy_manifest[1] if copy_manifest else "Cargo.toml")
    workspace = tomllib.loads(manifest.read_text(encoding="utf-8"))["workspace"]
    missing = [member for member in workspace["members"] if not (root / member / "Cargo.toml").is_file()]
    assert not missing, f"{stage} includes unavailable members: {missing}"
    assert "api" in workspace["members"]
    assert re.search(r"^ARG CARGO_CHEF_VERSION=\d+\.\d+\.\d+$", dockerfile, flags=re.MULTILINE)
    assert "cargo install cargo-chef --version ${CARGO_CHEF_VERSION} --locked" in stages["chef"]
