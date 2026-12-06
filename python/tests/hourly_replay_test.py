import json
from dataclasses import dataclass
from decimal import Decimal
from functools import partial

import pytest
from glitch.engine import replay_hourly
from glitch.techniques import TECHNIQUES, Batch

HOUR = 3_600_000


@dataclass(frozen=True)
class Candle:
    end_ms: int
    high: Decimal
    low: Decimal
    close: Decimal


@dataclass(frozen=True)
class Funding:
    time_ms: int
    rate: Decimal


@pytest.mark.parametrize(
    ("technique", "close", "rate", "direction"),
    [
        ("breakout_24_12", "102", "0.01", 1),
        ("funding_carry_24", "100", "-0.01", 1),
    ],
)
def test_registered_technique_replays_at_next_open(technique: str, close: str, rate: str, direction: int) -> None:
    candles = [
        Candle(
            (i + 1) * HOUR, Decimal("102" if i == 24 else "101"), Decimal("99"), Decimal(close if i == 24 else "100")
        )
        for i in range(28)
    ]
    funding = [Funding(i * HOUR, Decimal(rate)) for i in range(28)]
    signals = list(TECHNIQUES[technique].signal(Batch(candles, funding), None))
    bars = [(c.end_ms - HOUR, "100", str(c.high), str(c.low), str(c.close)) for c in candles]
    events = [(event.time_ms, str(event.rate)) for event in funding]
    replay = partial(
        replay_hourly,
        bars,
        events,
        signals,
        initial_cash="100",
        exposure="0.25",
        min_notional="10",
        size_decimals=2,
        fee_bps="10",
        slippage_bps="0",
    )
    result = json.loads(replay(credit_funding=True))
    assert result["engine_id"] == "hourly-paper-v1"
    assert result["live_eligible"] is False
    entry_hour = 25 if technique == "breakout_24_12" else 24
    assert [(f["time_ms"], f["direction"], f["reduce_only"]) for f in result["fills"]] == [
        (entry_hour * HOUR, direction, False),
        (27 * HOUR, -direction, True),
    ]
    assert [Decimal(f["quantity"]) for f in result["fills"]] == [Decimal("0.24")] * 2
    assert [Decimal(f["fee"]) for f in result["fills"]] == [Decimal("0.024")] * 2
    funding_paid = Decimal(rate) * Decimal(24) * (27 - entry_hour)
    assert Decimal(result["funding_paid"]) == funding_paid
    assert Decimal(result["equity"][-1]) == Decimal("99.952") - funding_paid

    stress = json.loads(replay(credit_funding=False))
    assert Decimal(stress["funding_paid"]) == max(Decimal(0), funding_paid)


def test_native_replay_rejects_bad_inputs() -> None:
    bars = [(0, "100", "101", "99", "100"), (HOUR, "100", "101", "99", "100")]

    def replay(signals: list[int], initial_cash: str) -> str:
        return replay_hourly(
            bars,
            [],
            signals,
            initial_cash=initial_cash,
            exposure="0.25",
            min_notional="10",
            size_decimals=2,
            fee_bps="10",
            slippage_bps="0",
            credit_funding=True,
        )

    with pytest.raises(ValueError, match="invalid hourly replay inputs"):
        replay([0, 2], "100")
    with pytest.raises(ValueError, match="invalid decimal"):
        replay([0, 0], "NaN")
