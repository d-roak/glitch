import hashlib
import json
from pathlib import Path

import pytest

from tools.check_provenance import check_frozen, provenance_report

ROOT = Path(__file__).resolve().parents[2]


def test_repository_snapshot() -> None:
    # Pin the reviewed snapshot in shallow CI checkouts without fetching history.
    digest = hashlib.sha256((ROOT / "legacy/MANIFEST.sha256").read_bytes()).hexdigest()
    assert digest == "c19360396652c3ff7f06aa416b2201b3dccea89ffc756f8e2d1648b2ad3c4ba0"


def test_repository_frozen_files() -> None:
    check_frozen(ROOT)


def test_frozen_edit_and_missing_file_are_rejected(tmp_path: Path) -> None:
    frozen = tmp_path / "legacy/quant/frozen.py"
    frozen.parent.mkdir(parents=True)
    original = b"# original\n"
    digest = hashlib.sha256(original).hexdigest()
    (tmp_path / "legacy/MANIFEST.sha256").write_text(f"{digest}  quant/frozen.py\n", encoding="utf-8")
    frozen.write_bytes(original)
    check_frozen(tmp_path)
    frozen.write_bytes(b"# changed\n")
    with pytest.raises(ValueError, match=r"quant/frozen\.py: SHA-256 mismatch"):
        check_frozen(tmp_path)
    frozen.unlink()
    with pytest.raises(ValueError, match=r"quant/frozen\.py: missing"):
        check_frozen(tmp_path)


def test_provenance_reports_all_nested_maps(tmp_path: Path) -> None:
    (tmp_path / "legacy").mkdir()
    studies = tmp_path / "docs/experiments"
    studies.mkdir(parents=True)
    (tmp_path / "legacy/MANIFEST.sha256").write_text(f"{'a' * 64}  quant/example.py\n", encoding="utf-8")
    (studies / "example-provenance.json").write_text(
        json.dumps(
            {
                "code_sha256": {"example.py": "a" * 64},
                "nested": [{"code_sha256": {"example.py": "b" * 64, "unknown.py": "c" * 64}}],
            }
        ),
        encoding="utf-8",
    )
    report = provenance_report(tmp_path)
    assert "example-provenance.json — stale" in report
    assert "/code_sha256/example.py: match" in report
    assert "/nested/0/code_sha256/example.py: mismatch" in report
    assert "/nested/0/code_sha256/unknown.py: absent from manifest" in report
