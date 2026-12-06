"""Opt-in replay tests for exported revisions of the retired Docker setup."""

import os
import shutil
import subprocess
from pathlib import Path
from string import ascii_lowercase
from tempfile import TemporaryDirectory

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

HISTORICAL_ROOT = os.environ.get("GLITCH_HISTORICAL_ROOT")
pytestmark = pytest.mark.skipif(HISTORICAL_ROOT is None, reason="requires an exported historical checkout")


@settings(derandomize=True, database=None, max_examples=16)
@given(domain=st.text(alphabet=ascii_lowercase, min_size=1, max_size=14))
def test_retired_bootstrap_creates_defaults_then_preserves_override(domain: str) -> None:
    assert HISTORICAL_ROOT is not None
    source = Path(HISTORICAL_ROOT) / "infra/docker"
    with TemporaryDirectory() as directory:
        root = Path(directory)
        script = root / "init-env.sh"
        assert (source / script.name).is_file()
        shutil.copyfile(source / script.name, script)
        example = b"GLITCH_DOMAIN=example.test\n"
        (root / ".env.example").write_bytes(example)
        environment = {"PATH": "/usr/bin:/bin"}
        subprocess.run(["/bin/sh", str(script)], env=environment, check=True, capture_output=True)
        assert (root / ".env").read_bytes() == example

        override = f"GLITCH_DOMAIN={domain}.test\n".encode()
        (root / ".env").write_bytes(override)
        subprocess.run(["/bin/sh", str(script)], env=environment, check=True, capture_output=True)
        assert (root / ".env").read_bytes() == override
        compose = (source / "docker-compose.yml").read_text(encoding="utf-8")
        assert "GLITCH_DOMAIN: ${GLITCH_DOMAIN:-glitch.trading}" in compose


@settings(derandomize=True, database=None, max_examples=12)
@given(workspace=st.text(alphabet=ascii_lowercase, min_size=1, max_size=12))
def test_retired_web_build_copy_has_a_public_source_directory(workspace: str) -> None:
    assert HISTORICAL_ROOT is not None
    root = Path(HISTORICAL_ROOT)
    dockerfile = (root / "infra/docker/webapp.Dockerfile").read_text(encoding="utf-8")
    assert "/repo/webapp/public ./webapp/public" in dockerfile
    with TemporaryDirectory() as directory:
        context = Path(directory) / workspace
        shutil.copytree(root / "webapp", context)
        assert (context / "public").is_dir()
