from __future__ import annotations

from dataclasses import dataclass
from decimal import Decimal

import pytest
from glitch.models.binary_fair_value import TECHNIQUE_ID, ProbabilityBounds, scenario_up
from glitch.models.volatility import (
    MinuteClose,
    MinuteOHLC,
    MinuteRange,
    bipower_forecasts,
    forecasts,
    garman_klass_forecasts,
    hourly_seasonality_forecasts,
    medrv_forecasts,
    minrv_forecasts,
    parkinson_forecasts,
    phase_seasonality_forecasts,
    yang_zhang_forecasts,
)

D = Decimal
VOLATILITY = D("0.03")
NOW = 100_000


@dataclass(frozen=True)
class Market:
    condition_id: str = "0x" + "1" * 64
    rule_hash: str = "2" * 64
    start_ms: int = 0
    end_ms: int = 300_000
    strike: Decimal = D("100")
    twap_seconds: int = 60


def bounds(
    market: Market,
    *,
    now_ms: int = NOW,
    futures_offset: int = 0,
    oracle_offset: int = 0,
    volatility: Decimal = VOLATILITY,
) -> ProbabilityBounds:
    return scenario_up(
        market,
        futures_price=D("100.5"),
        oracle_price=D("100.4"),
        futures_source_ms=now_ms + futures_offset,
        oracle_source_ms=now_ms + oracle_offset,
        now_ms=now_ms,
        volatility_per_sqrt_second=volatility,
        basis_uncertainty=D("0.2"),
        twap_uncertainty=D("0.1"),
        probability_uncertainty=D("0.05"),
    )


def test_bounds_bind_to_the_exact_paper_contract() -> None:
    market = Market()
    estimate = bounds(market)
    assert TECHNIQUE_ID == "fair_value.scenario_up@1"
    assert (estimate.condition_id, estimate.rule_hash, estimate.as_of_ms) == (
        market.condition_id,
        market.rule_hash,
        NOW,
    )
    assert D(0) <= estimate.lower <= estimate.upper <= D(1)
    assert estimate.live_eligible is False


@pytest.mark.parametrize("offset", [-2001, 1])
def test_each_price_must_be_fresh(offset: int) -> None:
    market = Market()
    with pytest.raises(ValueError, match="future or stale"):
        bounds(market, futures_offset=offset)
    with pytest.raises(ValueError, match="future or stale"):
        bounds(market, oracle_offset=offset)


def test_refuses_boundary_of_final_averaging_window() -> None:
    market = Market()
    assert bounds(market, now_ms=239_999).live_eligible is False
    with pytest.raises(ValueError, match="final averaging window"):
        bounds(market, now_ms=240_000)


def test_estimator_refuses_precision_loss() -> None:
    market = Market()
    with pytest.raises(ValueError, match="round-trip through float"):
        bounds(market, volatility=D("0.0300000000000000000001"))


def test_scenario_accepts_causal_volatility_in_price_units_per_sqrt_second() -> None:
    observations = tuple(MinuteClose(index * 60_000, D(100 + index * 3)) for index in range(61))
    for forecast_pair in (
        forecasts,
        bipower_forecasts,
        minrv_forecasts,
        medrv_forecasts,
        hourly_seasonality_forecasts,
        phase_seasonality_forecasts,
    ):
        for forecast in forecast_pair(observations)[0]:
            sigma = forecast.sigma
            assert sigma is not None
            assert bounds(Market(), volatility=sigma).label == "uncalibrated_normal_scenario"


def test_scenario_accepts_parkinson_sigma() -> None:
    bars = tuple(MinuteRange(index * 60_000, D(100), D(102), D(98)) for index in range(61))
    sigma = parkinson_forecasts(bars)[0][1].sigma
    assert sigma is not None
    assert bounds(Market(), volatility=sigma).label == "uncalibrated_normal_scenario"


def test_scenario_accepts_ohlc_sigma() -> None:
    bars = tuple(MinuteOHLC(index * 60_000, D(100), D(102), D(98), D(99)) for index in range(61))
    for forecast_pair in (garman_klass_forecasts, yang_zhang_forecasts):
        sigma = forecast_pair(bars)[0][1].sigma
        assert sigma is not None
        assert bounds(Market(), volatility=sigma).label == "uncalibrated_normal_scenario"
