"""Regression cases for point-in-time access to cached historical data."""

from dataclasses import replace
from decimal import Decimal

import pytest

from quant.data import HOUR_MS, Candle, Dataset, Funding
from quant.pit import PitBatch, PitView


@pytest.fixture
def dataset() -> Dataset:
    price = Decimal("100.000000000000000001")
    return Dataset(
        "mainnet",
        "BTC",
        "1h",
        0,
        2 * HOUR_MS,
        3 * HOUR_MS,
        tuple(Candle(start, start + HOUR_MS, price, price, price, price, Decimal("1.2"), 1) for start in (0, HOUR_MS)),
        (Funding(1, Decimal("-0.000000000000000001"), Decimal("0")), Funding(HOUR_MS, Decimal("0"), Decimal("0"))),
    )


def test_closed_candles_keep_exact_prices_and_timing(dataset: Dataset) -> None:
    assert PitView(dataset, HOUR_MS - 1).candles("BTC", "1h", 10) == ()
    (row,) = PitView(dataset, HOUR_MS).candles("BTC", "1h", 10)
    assert row.record == dataset.candles[0]
    assert row.record.close == Decimal("100.000000000000000001")
    assert row.source_ms == row.available_ms == HOUR_MS
    assert row.received_ms is None


def test_funding_becomes_visible_at_event_time(dataset: Dataset) -> None:
    assert PitView(dataset, 0).funding("BTC", 10) == ()
    (row,) = PitView(dataset, 1).funding("BTC", 10)
    assert row.record.rate == Decimal("-0.000000000000000001")
    assert row.source_ms == row.available_ms == 1
    assert row.received_ms is None
    assert len(PitView(dataset, HOUR_MS - 1).funding("BTC", 10)) == 1
    assert len(PitView(dataset, HOUR_MS).funding("BTC", 10)) == 2


def test_batch_preserves_order_duplicates_and_lookback(dataset: Dataset) -> None:
    decisions = (2 * HOUR_MS, 0, HOUR_MS, HOUR_MS)
    batch = PitBatch(dataset, decisions)
    assert [view.decision_ms for view in batch] == list(decisions)
    assert [view.candles("BTC", "1h", 10) for view in batch] == [
        PitView(dataset, decision).candles("BTC", "1h", 10) for decision in decisions
    ]
    first = next(iter(batch))
    assert tuple(row.record for row in first.candles("BTC", "1h", 1)) == dataset.candles[-1:]
    assert tuple(row.record for row in first.funding("BTC", 1)) == dataset.funding[-1:]
    assert first.candles("BTC", "1h", 0) == ()
    assert first.funding("BTC", 0) == ()


def test_view_rejects_invalid_inputs(dataset: Dataset) -> None:
    with pytest.raises(ValueError, match="decision_ms"):
        PitView(dataset, -1)
    with pytest.raises(ValueError, match="decision_ms"):
        PitBatch(dataset, (0, True))
    with pytest.raises(ValueError, match="coverage"):
        PitBatch(replace(dataset, candles=()), ())
    view = PitView(dataset, 0)
    with pytest.raises(ValueError, match="instrument"):
        view.funding("ETH", 1)
    with pytest.raises(ValueError, match="interval"):
        view.candles("BTC", "5m", 1)
    with pytest.raises(ValueError, match="lookback"):
        view.funding("BTC", True)
