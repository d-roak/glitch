"""Regression coverage for frozen source and standalone wheel ownership."""

import ast
import hashlib
import json
from pathlib import Path

from hypothesis import given, settings
from hypothesis import strategies as st

ROOT = Path(__file__).resolve().parents[2]


@settings(derandomize=True, database=None)
@given(module=st.sampled_from(("batch.py", "data.py")))
def test_worked_study_preserves_historical_input_source_hashes(module: str) -> None:
    provenance = ROOT / "docs/experiments/replication-001-provenance.json"
    hashes = json.loads(provenance.read_text(encoding="utf-8"))["code_sha256"]
    source_root = ROOT / "legacy/quant" if (ROOT / "legacy/quant").is_dir() else ROOT / "quant"
    assert hashlib.sha256((source_root / module).read_bytes()).hexdigest() == hashes[module]


@settings(derandomize=True, database=None)
@given(checkout_module=st.sampled_from(("quant.lab_batch", "quant.polymarket_research")))
def test_wheel_cli_has_no_direct_import_of_checkout_only_module(checkout_module: str) -> None:
    source = ROOT / "python/src/glitch/lab/cli.py"
    tree = ast.parse(source.read_text(encoding="utf-8"))
    imports = {node.module for node in ast.walk(tree) if isinstance(node, ast.ImportFrom)}
    imports.update(alias.name for node in ast.walk(tree) if isinstance(node, ast.Import) for alias in node.names)
    assert checkout_module not in imports
