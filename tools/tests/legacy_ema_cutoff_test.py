"""Regression coverage for the archived EMA evaluator."""

import json
from decimal import Decimal
from importlib import import_module
from pathlib import Path

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"
MINUTE_MS = 60_000
HISTORY_MINUTES = 60


@settings(derandomize=True, database=None)
@given(cutoff_minute=st.integers(min_value=30, max_value=HISTORY_MINUTES))
def test_ema_requires_integer_milliseconds_even_at_valid_cutoffs(cutoff_minute: int) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        data = import_module("quant.data")
        ema3 = import_module("quant.ema3")

    price = Decimal(100)
    zero = Decimal(0)
    market = data.Dataset(
        "testnet",
        "BTC",
        "1m",
        0,
        HISTORY_MINUTES * MINUTE_MS,
        HISTORY_MINUTES * MINUTE_MS,
        tuple(
            data.Candle(index * MINUTE_MS, (index + 1) * MINUTE_MS, price, price, price, price, zero, 0)
            for index in range(HISTORY_MINUTES)
        ),
        (data.Funding(0, zero, zero),),
    )
    cutoff = cutoff_minute * MINUTE_MS
    assert ema3.evaluate_ema3(market, as_of_ms=cutoff).as_of_ms == cutoff

    decoded_float = json.loads(f"{cutoff}.0")
    with pytest.raises(ValueError, match="integer millisecond timestamp"):
        ema3.evaluate_ema3(market, as_of_ms=decoded_float)
