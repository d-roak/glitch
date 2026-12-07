"""A continuous connection can still contain gaps in receipt and source times."""

from importlib import import_module
from pathlib import Path
from tempfile import TemporaryDirectory

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"


@settings(derandomize=True, database=None, max_examples=24, deadline=None)
@given(receipt_gap=st.integers(250, 20_000), source_gap=st.integers(1, 200))
def test_continuous_capture_keeps_receipt_and_source_gaps_separate(receipt_gap: int, source_gap: int) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        fixtures = import_module("quant.tick_quality_test")

    first = fixtures._record("message", fixtures._quote(timestamp=1_050), 1_100)
    second = fixtures._record("message", fixtures._quote(timestamp=1_050 + source_gap), 1_100 + receipt_gap)
    second["monotonic_ns"] = 1_101_000_000

    with TemporaryDirectory() as working_dir:
        capture = fixtures._capture(Path(working_dir) / "capture", [first, second])
        result = fixtures.summarize_ticks(capture)

    assert result["continuous_connection"] is True
    assert result["connection_gaps"] == []
    series = result["market"]["bbo:BTC"]
    assert series.get("max_receipt_gap_ms") == receipt_gap
    assert series.get("max_source_gap_ms") == source_gap
