from decimal import Decimal

import pytest

from glitch.lab.pit import Book, Candle, Funding, Observation, Quote, Static, Trade, build_view


def test_engine_view_bounds_every_stream() -> None:
    price = Decimal("0.5000000000000000000000000001")
    closed = Candle(80, 90, price, price, price, price)
    boundary = Candle(90, 100, price, price, price, price)
    future = Candle(100, 110, price, price, price, price)
    book = Book((Quote(price, Decimal("1.125")),), ())
    trade = Trade(price, Decimal("1.125"))
    metadata = Static("condition", "rule-hash", price, True, Decimal("20"))
    view = build_view(
        decision_ms=100,
        next_open_ms=100,
        latency_ms=5,
        candles={
            ("BTC", "1m"): (
                Observation(future, 110, None, 110),
                Observation(boundary, 100, 101, 101),
                Observation(closed, 90, None, 90),
            ),
        },
        funding={"BTC": (Observation(Funding(price), 99, None, 100), Observation(Funding(price), 100, None, 100))},
        books={
            "up": (
                Observation(book, 92, 95, 95),
                Observation(book, 93, 96, 96),
                Observation(book, 94, 95, 101),
                Observation(book, 95, None, 95),
            ),
        },
        trades={"up": (Observation(trade, 90, 100, 100), Observation(trade, 91, 101, 101))},
        static={"up": (Observation(metadata, 80, None, 80), Observation(metadata, 100, None, 101))},
    )
    assert view.decision_ms == 100
    assert view.candles("BTC", "1m", 1) == (Observation(closed, 90, None, 90),)
    assert view.candles("BTC", "1m", 0) == ()
    assert view.funding("BTC", 10) == (Observation(Funding(price), 99, None, 100),)
    assert view.book("up") == Observation(book, 92, 95, 95)
    assert view.trades("up", 90) == (Observation(trade, 90, 100, 100),)
    assert view.trades("up", 91) == ()
    assert view.static("up") == Observation(metadata, 80, None, 80)
    assert not hasattr(view, "__dict__")


def test_rejects_availability_before_receipt_and_candle_before_close() -> None:
    with pytest.raises(ValueError):
        Observation(Funding(Decimal("0")), 10, 12, 11)
    price = Decimal("10")
    candle = Candle(0, 10, price, price, price, price)
    with pytest.raises(ValueError):
        build_view(
            decision_ms=8,
            next_open_ms=8,
            latency_ms=0,
            candles={("BTC", "1m"): (Observation(candle, 8, None, 8),)},
            funding={},
            books={},
            trades={},
            static={},
        )
