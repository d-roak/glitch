from pathlib import Path

from tools.check_provenance import read_manifest

ROOT = Path(__file__).resolve().parents[2]


def test_python_core_is_archive_only() -> None:
    assert not (ROOT / "quant").exists()
    archive = ROOT / "legacy"
    manifest = read_manifest(ROOT)
    assert {
        path.relative_to(archive).as_posix()
        for path in (archive / "quant").rglob("*")
        if path.is_file() and "__pycache__" not in path.parts
    } == {path for path in manifest if path.startswith("quant/")}
