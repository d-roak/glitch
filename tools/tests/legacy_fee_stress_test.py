"""Generated holdouts for the archived evaluator's independent cost stresses."""

from decimal import ROUND_DOWN, Decimal
from importlib import import_module
from pathlib import Path

import pytest
from hypothesis import example, given, settings
from hypothesis import strategies as st

HOUR_MS = 3_600_000


@pytest.mark.parametrize(
    "coin, minimum_fee_tenths, multiplier, floor_bps",
    [("BTC", 0, 2, 9), ("xyz:GOLD", 90, 3, 27)],
    ids=["native", "rwa"],
)
@settings(max_examples=64, derandomize=True, database=None)
@given(
    extra_fee_tenths=st.integers(min_value=0, max_value=410),
    initial_price=st.integers(min_value=80, max_value=160),
    step_cents=st.integers(min_value=20, max_value=40),
    hours=st.integers(min_value=500, max_value=600),
    size_decimals=st.integers(min_value=2, max_value=4),
)
@example(extra_fee_tenths=0, initial_price=100, step_cents=20, hours=500, size_decimals=3)
@example(extra_fee_tenths=45, initial_price=100, step_cents=20, hours=500, size_decimals=3)
def test_fee_stress_charges_higher_fees_at_base_slippage(
    coin: str,
    minimum_fee_tenths: int,
    multiplier: int,
    floor_bps: int,
    extra_fee_tenths: int,
    initial_price: int,
    step_cents: int,
    hours: int,
    size_decimals: int,
) -> None:
    with pytest.MonkeyPatch.context() as imports:
        imports.syspath_prepend(str(Path(__file__).resolve().parents[2] / "legacy"))
        data = import_module("quant.data")
        experiment = import_module("quant.experiment")

    # A rising path selects a trend and produces one long round trip in each
    # holdout. Open equals close so both historical terminal rules use the same price.
    prices = tuple(Decimal(initial_price) + Decimal(i * step_cents).scaleb(-2) for i in range(hours))
    candles = tuple(
        data.Candle(i * HOUR_MS, (i + 1) * HOUR_MS, price, price, price, price, Decimal(1), 1)
        for i, price in enumerate(prices)
    )
    zero = Decimal(0)
    funding = tuple(data.Funding(i * HOUR_MS, zero, zero) for i in range(hours))
    end_ms = hours * HOUR_MS
    dataset = data.Dataset("mainnet", coin, "1h", 0, end_ms, end_ms + 1, candles, funding)
    base_fee = Decimal(minimum_fee_tenths + extra_fee_tenths).scaleb(-1)
    report = experiment.evaluate(dataset, sz_decimals=size_decimals, fee_bps=base_fee)

    stress_fee = max(Decimal(floor_bps), base_fee * multiplier)
    assert report["selected_candidate"] in {"trend_8_32", "trend_16_64", "trend_24_96"}
    assert "fee_stress_bps_per_fill" in report, "holdout report is missing the independent fee stress"
    assert Decimal(report["fee_stress_bps_per_fill"]) == stress_fee

    entry_open = prices[hours * 4 // 5 + 1]
    exit_open = prices[-1]
    lot = Decimal(1).scaleb(-size_decimals)
    for field, fee_bps, slip_bps in (
        ("holdout", base_fee, 2),
        ("stressed_holdout", base_fee, 10),
        ("fee_stressed_holdout", stress_fee, 2),
    ):
        fee_rate = fee_bps.scaleb(-4)
        slip_rate = Decimal(slip_bps).scaleb(-4)
        buy = entry_open * (1 + slip_rate)
        sell = exit_open * (1 - slip_rate)
        quantity = (Decimal(25) / (buy * (1 + fee_rate))).quantize(lot, rounding=ROUND_DOWN)
        fees = quantity * (buy + sell) * fee_rate
        ending = Decimal(100) + quantity * (sell - buy) - fees

        metrics = report[field]
        assert metrics["fills"] == 2
        assert metrics["closed_positions"] == 1
        assert Decimal(metrics["fees_usdc"]) == fees
        assert Decimal(metrics["ending_usdc"]) == ending

    base, stress = report["holdout"], report["fee_stressed_holdout"]
    assert Decimal(stress["fees_usdc"]) > Decimal(base["fees_usdc"])
    assert Decimal(stress["ending_usdc"]) < Decimal(base["ending_usdc"])
