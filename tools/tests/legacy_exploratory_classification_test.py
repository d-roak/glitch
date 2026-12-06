"""Regression coverage for the archived exploratory trial classification."""

from dataclasses import replace
from importlib import import_module
from pathlib import Path

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"


@settings(derandomize=True, database=None, max_examples=8, deadline=None)
@given(passes=st.booleans(), exploratory=st.booleans())
def test_exploratory_baseline_cannot_be_promoted_on_gate_status(passes: bool, exploratory: bool) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        replication = import_module("quant.replication")
        fixtures = import_module("quant.replication_test")

    trial = replication.evaluate_trial(fixtures.intraday_sample(4), "reversal_15m", sz_decimals=5)
    trial = replace(
        trial,
        candidate="reversal_15m" if exploratory else "alvarez_rsi5_hourly",
        reasons=() if passes else ("Candidate failed the numerical gate",),
    )
    assert trial.passes is passes
    if exploratory:
        assert trial.status == "exploratory_only"
    else:
        assert trial.status == ("historical_lead_only" if passes else "rejected")
