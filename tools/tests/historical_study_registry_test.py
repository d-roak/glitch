"""Regression coverage for registry ownership at the Python binding boundary."""

from pathlib import Path

from hypothesis import given, settings
from hypothesis import strategies as st

ROOT = Path(__file__).resolve().parents[2]


@settings(derandomize=True, database=None)
@given(operation=st.sampled_from(("Registry::open_rw(", "DatasetCatalog::default(", "declare_study(", "run_study(")))
def test_binding_delegates_registry_lifecycle_to_the_lab(operation: str) -> None:
    source = (ROOT / "crates/glitch-py/src/study.rs").read_text(encoding="utf-8")
    binding = source.split("fn run_offline_study(", 1)[1].split("\nfn ", 1)[0]
    assert operation not in binding
    assert "run_new_study(" in binding
