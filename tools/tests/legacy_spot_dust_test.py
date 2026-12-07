"""Regression coverage for separating archived spot dust from perpetual fills."""

from importlib import import_module
from pathlib import Path
from string import ascii_uppercase

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"


@settings(derandomize=True, database=None)
@given(
    spot_coin=st.one_of(
        st.integers(min_value=0, max_value=10_000).map(lambda index: f"@{index}"),
        st.text(alphabet=ascii_uppercase, min_size=1, max_size=8).map(lambda symbol: f"{symbol}/USDC"),
    ),
    fee_token=st.sampled_from(("USDC", "USDT")),
)
def test_spot_dust_is_excluded_without_losing_native_activity(spot_coin: str, fee_token: str) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        fixtures = import_module("quant.whale_analysis_test")

    opening = fixtures.fill(10, "0", "1", "B")
    closing = fixtures.fill(30, "1", "1", "A", "2")
    dust = {
        **fixtures.fill(20, "1", "1", "A", "20", coin=spot_coin),
        "dir": "Spot Dust Conversion",
        "feeToken": fee_token,
    }
    reference = fixtures.analyze([opening, closing])
    result = fixtures.analyze([opening, dust, closing])
    assert result["global"] == reference["global"]
    assert result["excluded"]["fills"][0]["reason"] == "spot"


@settings(derandomize=True, database=None)
@given(fee_token=st.sampled_from(("USDC", "USDT")), size=st.integers(min_value=1, max_value=10_000))
def test_spot_dust_requires_a_spot_coin(fee_token: str, size: int) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        fixtures = import_module("quant.whale_analysis_test")

    native_dust = {
        **fixtures.fill(20, str(size), str(size), "A", "20", coin="BTC"),
        "dir": "Spot Dust Conversion",
        "feeToken": fee_token,
    }
    with pytest.raises(ValueError, match="direction|spot"):
        fixtures.analyze([native_dust])
