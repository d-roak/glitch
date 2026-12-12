import ast
import json
from pathlib import Path

from hypothesis import given, settings
from hypothesis import strategies as st

ROOT = Path(__file__).resolve().parents[2]


def read_manifest() -> dict[str, str]:
    lines = (ROOT / "provenance/python-final.sha256").read_text(encoding="utf-8").splitlines()
    return {path: digest for digest, path in (line.split("  ", 1) for line in lines)}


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
    manifest = read_manifest()
    assert hashes
    assert hashes == {name: manifest[f"quant/{name}"] for name in hashes}
