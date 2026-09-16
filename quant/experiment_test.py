from __future__ import annotations

from dataclasses import replace
from decimal import Decimal

import pytest

from quant.data import HOUR_MS, Candle, Dataset, Funding
from quant.experiment import CANDIDATES, candidate_signals, evaluate


def dataset(count: int = 600) -> Dataset:
    candles = tuple(
        Candle(
            i * HOUR_MS,
            (i + 1) * HOUR_MS,
            Decimal(100 + i % 12),
            Decimal(112),
            Decimal(99),
            Decimal(100 + i % 12),
            Decimal(1),
            1,
        )
        for i in range(count)
    )
    funding = tuple(Funding(i * HOUR_MS + 1, Decimal("0.00001"), Decimal(0)) for i in range(count))
    return Dataset("mainnet", "BTC", "1h", 0, count * HOUR_MS, count * HOUR_MS + 1, candles, funding)


@pytest.mark.parametrize("candidate", CANDIDATES)
def test_candidate_does_not_depend_on_future(candidate: str) -> None:
    bars = dataset().candles
    assert candidate_signals(bars, candidate)[:300] == candidate_signals(bars[:300], candidate)


def test_rejects_insufficient_history() -> None:
    with pytest.raises(ValueError, match="500"):
        evaluate(dataset(100), sz_decimals=3)


def test_selection_cannot_see_holdout() -> None:
    original = dataset()
    altered = replace(
        original,
        candles=original.candles[:480]
        + tuple(
            replace(bar, open=Decimal(200), high=Decimal(210), low=Decimal(190), close=Decimal(200))
            for bar in original.candles[480:]
        ),
    )
    first = evaluate(original, sz_decimals=3)
    second = evaluate(altered, sz_decimals=3)
    assert first["selected_candidate"] == second["selected_candidate"]
    assert first["selection"] == second["selection"]


def test_report_is_reproducible_and_never_authorizes_live_trading() -> None:
    report = evaluate(dataset(), sz_decimals=3)
    assert report == evaluate(dataset(), sz_decimals=3)
    assert report["live_eligible"] is False
    assert report["initial_usdc"] == "100"


def test_rejects_unknown_candidate() -> None:
    with pytest.raises(ValueError, match="candidate"):
        candidate_signals(dataset().candles, "unknown")


def test_rejects_zero_volume_instead_of_inventing_fills() -> None:
    original = dataset()
    bars = (replace(original.candles[0], volume=Decimal(0)),) + original.candles[1:]
    with pytest.raises(ValueError, match="liquidity"):
        evaluate(replace(original, candles=bars), sz_decimals=3)


def test_rejects_invalid_fee_budget() -> None:
    with pytest.raises(ValueError, match="fee_bps"):
        evaluate(dataset(), sz_decimals=3, fee_bps=Decimal("NaN"))


@pytest.mark.parametrize("coin,fee,stress_fee", [("BTC", "4.5", "9.0"), ("xyz:GOLD", "9", "27")])
def test_fee_stress_is_separate_and_charges_higher_fees(coin: str, fee: str, stress_fee: str) -> None:
    original = dataset()
    bars = tuple(
        replace(
            bar,
            open=Decimal(100) + Decimal(i) / 10,
            close=Decimal(100) + Decimal(i) / 10,
            high=Decimal(101) + Decimal(i) / 10,
            low=Decimal(99) + Decimal(i) / 10,
        )
        for i, bar in enumerate(original.candles)
    )
    report = evaluate(replace(original, coin=coin, candles=bars), sz_decimals=3, fee_bps=Decimal(fee))
    assert report["schema_version"] == 2
    assert report["fee_stress_bps_per_fill"] == stress_fee
    base, stress = report["holdout"], report["fee_stressed_holdout"]
    assert isinstance(base, dict) and isinstance(stress, dict)
    assert Decimal(stress["fees_usdc"]) > Decimal(base["fees_usdc"])
    assert Decimal(stress["ending_usdc"]) < Decimal(base["ending_usdc"])


def test_fee_stress_failure_prevents_forward_promotion() -> None:
    report = evaluate(dataset(1200), sz_decimals=3, fee_bps=Decimal(200))
    base, stress = report["holdout"], report["fee_stressed_holdout"]
    assert isinstance(base, dict) and isinstance(stress, dict)
    assert Decimal(base["return_pct"]) > 0 >= Decimal(stress["return_pct"])
    reasons = report["reasons"]
    assert isinstance(reasons, list)
    assert "Holdout did not remain positive under higher fees at base slippage." in reasons
    assert report["decision"] == "no_edge_demonstrated"


@pytest.mark.parametrize("fee", ["5000", "9999"])
def test_rejects_fee_budget_whose_stress_exceeds_one_hundred_percent(fee: str) -> None:
    with pytest.raises(ValueError, match="stressed fee"):
        evaluate(dataset(), sz_decimals=3, fee_bps=Decimal(fee))
