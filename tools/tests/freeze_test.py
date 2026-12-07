import json
from pathlib import Path

import pytest

from tools.check_provenance import provenance_report, read_manifest

ROOT = Path(__file__).resolve().parents[2]


@pytest.mark.parametrize("record", ["bad  quant/frozen.py\n", f"{'a' * 64}  ../frozen.py\n"])
def test_malformed_manifest_entries_are_rejected(tmp_path: Path, record: str) -> None:
    manifest = tmp_path / "provenance/python-final.sha256"
    manifest.parent.mkdir()
    manifest.write_text(record, encoding="utf-8")
    with pytest.raises(ValueError, match="Invalid"):
        read_manifest(tmp_path)


def test_provenance_reports_all_nested_maps(tmp_path: Path) -> None:
    (tmp_path / "provenance").mkdir()
    studies = tmp_path / "docs/experiments"
    studies.mkdir(parents=True)
    (tmp_path / "provenance/python-final.sha256").write_text(f"{'a' * 64}  quant/example.py\n", encoding="utf-8")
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
