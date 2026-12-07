import hashlib
from pathlib import Path

from tools.check_provenance import read_manifest

ROOT = Path(__file__).resolve().parents[2]


def test_python_core_is_archive_only() -> None:
    assert not (ROOT / "quant").exists()
    assert not (ROOT / "legacy").exists()


def test_both_manifests_keep_reviewed_bytes() -> None:
    # Shallow checkouts can verify the manifests without fetching historical Git objects.
    expected = {
        "python-final.sha256": "c19360396652c3ff7f06aa416b2201b3dccea89ffc756f8e2d1648b2ad3c4ba0",
        "python-initial.sha256": "1046f66bcbfcbff3b627b24e86f9fb207f249ef92b85d857611b118c7cf4c027",
    }
    for name, digest in expected.items():
        assert hashlib.sha256((ROOT / "provenance" / name).read_bytes()).hexdigest() == digest


def test_statistics_vectors_keep_original_bytes() -> None:
    name = "statistics_parity_v1.json"
    assert hashlib.sha256((ROOT / "provenance" / name).read_bytes()).hexdigest() == read_manifest(ROOT)[f"quant/{name}"]
