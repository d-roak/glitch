import tomllib
from pathlib import Path

import pytest

from tools.boundary.source import scan_python, scan_rust

ROOT = Path(__file__).resolve().parents[2]


@pytest.mark.parametrize(
    "source",
    [
        "import quant.execution as execution",
        "from quant import wallet",
        "from quant.wallet import load",
        "importlib.import_module('quant.execution')",
        "open('./state/orders.db')",
        r"open(r'C:\data\state\orders.db')",
        "Path.cwd() / 'state' / 'orders.db'",
        "open(f'state/{name}')",
        "open('state' + '/' + name)",
        "Path('wallet.json').read_text()",
        "os.getenv('HYPERLIQUID_PRIVATE_KEY')",
    ],
)
def test_python_rejects_research_boundary_violations(source: str) -> None:
    assert scan_python(source)


def test_python_allows_relative_bindings_and_external_research_paths() -> None:
    assert scan_python("from . import _native\nopen('results/run.json')") == []


@pytest.mark.parametrize("marker", ["PRIVATE_KEY", "wallet.json", "state/", "HYPERLIQUID_", "POLYMARKET_"])
def test_rust_rejects_markers_outside_reviewed_files(tmp_path: Path, marker: str) -> None:
    source = tmp_path / "crates/glitch-lab/src/lib.rs"
    source.parent.mkdir(parents=True)
    source.write_text(f'const VALUE: &str = "{marker}";', encoding="utf-8")
    assert scan_rust(tmp_path, {}) == [f"crates/glitch-lab/src/lib.rs:1: {marker}"]


def test_rust_exceptions_are_file_and_marker_specific(tmp_path: Path) -> None:
    source = tmp_path / "crates/glitch-exec-hl/src/lib.rs"
    source.parent.mkdir(parents=True)
    source.write_text('const VALUE: &str = "HYPERLIQUID_PRIVATE_KEY";', encoding="utf-8")
    relative = source.relative_to(tmp_path).as_posix()
    assert scan_rust(tmp_path, {relative: ["PRIVATE_KEY"]}) == [f"{relative}:1: HYPERLIQUID_"]


def test_rust_cannot_allow_list_a_research_crate(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="invalid Rust source exception"):
        scan_rust(tmp_path, {"crates/glitch-lab/src/lib.rs": ["PRIVATE_KEY"]})


def test_rust_workspace_source_boundary() -> None:
    allowlist = tomllib.loads((Path(__file__).with_name("rust-allowlist.toml")).read_text(encoding="utf-8"))
    assert scan_rust(ROOT, allowlist["files"]) == []


def test_python_wheel_source_boundary() -> None:
    failures = [
        f"{source.relative_to(ROOT)}:{failure}"
        for source in sorted((ROOT / "python/src/glitch").rglob("*"))
        if source.suffix in {".py", ".pyi"}
        for failure in scan_python(source.read_text(encoding="utf-8"))
    ]
    assert failures == []
