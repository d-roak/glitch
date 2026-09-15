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
