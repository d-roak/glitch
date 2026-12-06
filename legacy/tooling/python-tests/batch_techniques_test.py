from array import array
from dataclasses import replace
from decimal import Decimal

import pytest
from glitch.techniques import TECHNIQUES, Batch

from quant.batch import evaluate_trial
from quant.candidates import signals_for
from quant.data import HOUR_MS, Candle, Dataset, Funding
from quant.technique import check_batch_causality


def synthetic_dataset(coin: str) -> Dataset:
    count = 1000
    candles = []
    funding = []
    for i in range(count):
        price = Decimal((100, 120, 80, 110)[i // 28 % 4])
        candles.append(Candle(i * HOUR_MS, (i + 1) * HOUR_MS, price, price + 1, price - 1, price, Decimal(1), 1))
        rate = Decimal("0.0002") if i // 32 % 2 == 0 else Decimal("-0.0002")
        funding.append(Funding(i * HOUR_MS, rate, Decimal(0)))
    return Dataset("mainnet", coin, "1h", 0, count * HOUR_MS, count * HOUR_MS, tuple(candles), tuple(funding))


@pytest.mark.parametrize("candidate", ["breakout_24_12", "funding_carry_24"])
@pytest.mark.parametrize(("coin", "precision"), [("BTC", 5), ("xyz:GOLD", 4)])
def test_matches_legacy_signals_and_exercises_cost_cases(candidate: str, coin: str, precision: int) -> None:
    dataset = synthetic_dataset(coin)
    result = TECHNIQUES[candidate].signal(Batch(dataset.candles, dataset.funding), None)
    assert result.typecode == "b"
    assert result == array("b", map(int, signals_for(dataset.candles, dataset.funding, candidate)))
    assert set(result) == {-1, 0, 1}
    trial = evaluate_trial(dataset, candidate, sz_decimals=precision)
    for base, stress in [(trial.base, trial.stress), *((block.base, block.stress) for block in trial.blocks)]:
        assert base.trades > 0 and stress.trades > 0
        assert stress.fees_usdc > base.fees_usdc > 0
        assert stress.funding_paid_usdc > base.funding_paid_usdc


@pytest.mark.parametrize("candidate", ["breakout_24_12", "funding_carry_24"])
def test_causality_guard(candidate: str) -> None:
    dataset = synthetic_dataset("BTC")
    batch = Batch(dataset.candles, dataset.funding)

    def altered(stop: int) -> Batch:
        candles = dataset.candles[:stop] + tuple(
            replace(bar, open=bar.open * 2, close=bar.close * 2, high=bar.high * 2, low=bar.low * 2)
            for bar in dataset.candles[stop:]
        )
        funding = dataset.funding[:stop] + tuple(replace(event, rate=-event.rate) for event in dataset.funding[stop:])
        return Batch(candles, funding)

    report = check_batch_causality(
        batch,
        size=len(dataset.candles),
        run=lambda inputs: TECHNIQUES[candidate].signal(inputs, None),
        prefix=lambda stop: Batch(dataset.candles[:stop], dataset.funding[:stop]),
        alter_future=altered,
        seed=192,
    )
    assert report.failure is None
    assert len(report.positions) == 64


def test_funding_at_next_open_is_excluded_and_invalid_funding_rejected() -> None:
    dataset = synthetic_dataset("BTC")
    candles = dataset.candles[:24]
    events = dataset.funding[:24]
    technique = TECHNIQUES["funding_carry_24"]
    boundary = replace(dataset.funding[24], rate=Decimal("-1"))
    assert technique.signal(Batch(candles, (*events, boundary)), None) == array("b", [0] * 23 + [-1])
    with pytest.raises(ValueError, match="consecutive hour"):
        technique.signal(Batch(candles, (*events[:-1], boundary)), None)
    with pytest.raises(ValueError, match="finite"):
        technique.signal(Batch(candles, (*events[:-1], replace(events[-1], rate=Decimal("NaN")))), None)


def test_invalid_close_is_rejected() -> None:
    dataset = synthetic_dataset("BTC")
    with pytest.raises(ValueError, match="finite and positive"):
        TECHNIQUES["breakout_24_12"].signal(Batch((replace(dataset.candles[0], close=Decimal(0)),), ()), None)
