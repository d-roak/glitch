"""Opt-in source-only replay of the retired course-link cleanup."""

import os
from pathlib import Path

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

HISTORICAL_ROOT = os.environ.get("GLITCH_HISTORICAL_ROOT")
pytestmark = pytest.mark.skipif(HISTORICAL_ROOT is None, reason="requires an exported historical checkout")
AFFECTED_NOTES = (
    "courses/Optiver — Trading as a Market Maker.md",
    "papers/The Economics of the Dealer Function — Treynor.md",
    "roadmap/Level 1 — Fundamentals.md",
)


@settings(derandomize=True, database=None)
@given(relative_path=st.sampled_from(AFFECTED_NOTES))
def test_retired_course_video_and_alias_are_no_longer_published(relative_path: str) -> None:
    assert HISTORICAL_ROOT is not None
    note = Path(HISTORICAL_ROOT) / "knowledge" / relative_path
    if note.is_file():
        source = note.read_text(encoding="utf-8")
        assert "youtube.com/watch?v=NuRFMqMFHFY" not in source
        assert "[[Optiver — Trading as a Market Maker]]" not in source
