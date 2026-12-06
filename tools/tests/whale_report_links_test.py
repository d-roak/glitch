"""Regression coverage for unavailable artifacts in the whale report."""

import re
from pathlib import Path
from urllib.parse import unquote, urlsplit

from hypothesis import given, settings
from hypothesis import strategies as st

REPORT = Path(__file__).resolve().parents[2] / "docs/experiments/whales-001.md"
ARTIFACTS = (
    "whales-polymarket-001-evidence.json",
    "whales-001-results-v2.json",
    "whales-active-001-results-v2.json",
    "whales-active-001-results.json",
)


@settings(derandomize=True, database=None)
@given(artifact=st.sampled_from(ARTIFACTS))
def test_legacy_whale_report_does_not_link_to_an_unavailable_artifact(artifact: str) -> None:
    report = REPORT.read_text(encoding="utf-8")
    assert artifact in report
    for target in re.findall(r"\[[^\]]*\]\(([^\s)]+)\)", report):
        parsed = urlsplit(target)
        if not (parsed.scheme or parsed.netloc) and Path(unquote(parsed.path)).name == artifact:
            assert (REPORT.parent / unquote(parsed.path)).is_file(), f"unavailable report link: {target}"
