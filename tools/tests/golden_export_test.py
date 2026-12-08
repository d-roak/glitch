import json
from decimal import Decimal
from pathlib import Path

import pytest

from tools.golden.export import ROOT, canonical, verify, write_snapshot


def test_canonical_preserves_decimal_precision_and_rejects_nonfinite_float() -> None:
    assert canonical({"z": Decimal("1.234567890123456789012345678"), "a": Decimal("-0.00")}) == (
        b'{"a":"-0.00","z":"1.234567890123456789012345678"}\n'
    )
    with pytest.raises(ValueError):
        canonical(float("nan"))


def test_snapshot_is_idempotent_and_append_only(tmp_path: Path) -> None:
    source = "a" * 64
    commit = "b" * 40
    root = tmp_path / "golden"
    write_snapshot(root, "risk", canonical({"result": "1"}), source, commit)
    base = (root / "MANIFEST.json").read_bytes()
    write_snapshot(root, "risk", canonical({"result": "1"}), source, "c" * 40)
    assert (root / "MANIFEST.json").read_bytes() == base
    with pytest.raises(ValueError, match="reason"):
        write_snapshot(root, "risk", canonical({"result": "2"}), source, commit)
    write_snapshot(root, "risk", canonical({"result": "2"}), source, commit, "changed result")
    verify(root, base)
    entries = json.loads((root / "MANIFEST.json").read_bytes())
    old_snapshot = root / entries[0]["file"]
    old_snapshot.write_bytes(old_snapshot.read_bytes() + b" ")
    with pytest.raises(ValueError, match="digest"):
        verify(root, base)
    old_snapshot.unlink()
    with pytest.raises(FileNotFoundError):
        verify(root, base)
    (root / "MANIFEST.json").write_bytes(canonical([]))
    with pytest.raises(ValueError, match="append-only"):
        verify(root, base)


def test_committed_fixtures_are_canonical_and_match_the_manifest() -> None:
    verify(ROOT / "golden")
