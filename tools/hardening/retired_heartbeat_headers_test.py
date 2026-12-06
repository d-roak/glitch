"""Opt-in source inspection for the retired heartbeat header repair."""

import os
import re
from pathlib import Path

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

HISTORICAL_ROOT = os.environ.get("GLITCH_HISTORICAL_ROOT")
pytestmark = pytest.mark.skipif(HISTORICAL_ROOT is None, reason="requires an exported historical checkout")


@settings(derandomize=True, database=None)
@given(binding=st.sampled_from((("POLY_ADDRESS", "funder"), ("POLY_API_KEY", "headers.api_key"))))
def test_retired_heartbeat_binds_distinct_identity_headers(binding: tuple[str, str]) -> None:
    assert HISTORICAL_ROOT is not None
    source_path = Path(HISTORICAL_ROOT) / "execution/polymarket/src/heartbeat.rs"
    source = source_path.read_text(encoding="utf-8")
    header, expression = binding
    arguments = re.findall(rf'\.header\("{header}",\s*&([^)]*)\)', source)
    assert arguments == [expression]
