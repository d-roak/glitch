"""Regression coverage for frozen source and standalone wheel ownership."""

import ast
import json
from pathlib import Path

from hypothesis import given, settings
from hypothesis import strategies as st

from tools.check_provenance import read_manifest

ROOT = Path(__file__).resolve().parents[2]


@settings(derandomize=True, database=None)
@given(module=st.sampled_from(("batch.py", "data.py")))
def test_worked_study_preserves_historical_input_source_hashes(module: str) -> None:
    provenance = ROOT / "docs/experiments/replication-001-provenance.json"
    hashes = json.loads(provenance.read_text(encoding="utf-8"))["code_sha256"]
    assert read_manifest(ROOT)[f"quant/{module}"] == hashes[module]


@settings(derandomize=True, database=None)
@given(checkout_module=st.sampled_from(("quant.lab_batch", "quant.polymarket_research")))
def test_wheel_cli_has_no_direct_import_of_checkout_only_module(checkout_module: str) -> None:
    source = ROOT / "python/src/glitch/lab/cli.py"
    tree = ast.parse(source.read_text(encoding="utf-8"))
    imports = {node.module for node in ast.walk(tree) if isinstance(node, ast.ImportFrom)}
    imports.update(alias.name for node in ast.walk(tree) if isinstance(node, ast.Import) for alias in node.names)
    assert checkout_module not in imports


def test_forward_declaration_preserves_historical_input_source_hashes() -> None:
    declaration = ROOT / "crates/glitch-engine/tests/fixtures/forward-declaration.json"
    hashes = json.loads(declaration.read_bytes())["code_sha256"]
    manifest = read_manifest(ROOT)
    assert hashes
    assert hashes == {name: manifest[f"quant/{name}"] for name in hashes}
