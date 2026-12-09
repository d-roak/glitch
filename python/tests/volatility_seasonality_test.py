from collections.abc import Callable, Sequence
from decimal import Decimal
from math import log, sqrt

import pytest
from glitch.models.volatility import (
    MINUTE_MS,
    Asset,
    Benchmark,
    Forecast,
    MinuteClose,
    Source,
    benchmark_hourly_seasonality,
    benchmark_phase_seasonality,
    hourly_seasonality_forecasts,
    phase_seasonality_forecasts,
)
from hypothesis import given
from hypothesis import strategies as st


def tape(prices: Sequence[int], start_minute: int = 0) -> tuple[MinuteClose, ...]:
    return tuple(
        MinuteClose(minute * MINUTE_MS, Decimal(price)) for minute, price in enumerate(prices, start=start_minute)
    )


def test_shrinkage_and_next_minute_phase_accounting() -> None:
    observations = tape([*range(100, 160), 162, 172])
    pooled = (59 + 9) / 60
    # At 01:00 the next endpoint is 01:01. Its UTC hour has one
    # completed change of magnitude 3. Its modulo-five cell has twelve of magnitude 1.
    hourly_multiplier = 1 + (sqrt(9 / pooled) - 1) / 61
    phase_multiplier = 1 + (sqrt(1 / pooled) - 1) * 12 / 72
    for forecast, run, multiplier in (
        (hourly_seasonality_forecasts, benchmark_hourly_seasonality, hourly_multiplier),
        (phase_seasonality_forecasts, benchmark_phase_seasonality, phase_multiplier),
    ):
        control, candidate = forecast(observations)[0]
        expected = pooled * multiplier**2
        assert control.variance == pytest.approx(pooled)
        assert candidate.variance == pytest.approx(expected)
        assert candidate.sigma is not None
        assert float(candidate.sigma) == pytest.approx(sqrt(pooled / 60) * multiplier)
        report = run(Asset.BTC, Source.SYNTHETIC, observations)
        assert report.trials[1].estimator == candidate.estimator
        assert report.first_forecast_ms == 60 * MINUTE_MS
        assert report.last_target_ms == 61 * MINUTE_MS
        assert report.trials[1].qlike == pytest.approx(log(expected) + 100 / expected)
        assert report.trials[1].mse == pytest.approx((100 - expected) ** 2)
        assert report.paired is not None
        assert report.paired.scored == 1


def test_unseen_next_hour_defaults_to_neutral_at_midnight() -> None:
    control, candidate = hourly_seasonality_forecasts(tape([*range(100, 160), 162], 1379))[0]
    assert control.as_of_ms == 1439 * MINUTE_MS
    assert candidate.variance == control.variance


@pytest.mark.parametrize("run", [benchmark_hourly_seasonality, benchmark_phase_seasonality])
def test_constant_flat_and_invalid_inputs(
    run: Callable[[Asset, Source, Sequence[MinuteClose]], Benchmark],
) -> None:
    constant = tape(range(100, 162))
    report = run(Asset.SOL, Source.HYPERLIQUID, constant)
    assert report.trials[1].qlike == report.trials[0].qlike == 1
    assert report.trials[1].mse == report.trials[0].mse == 0
    assert report.source is Source.HYPERLIQUID
    flat = run(Asset.ETH, Source.SYNTHETIC, tape([100] * 62))
    assert [(trial.scored, trial.zero_variance) for trial in flat.trials] == [(0, 1), (0, 1)]
    assert flat.paired is None
    with pytest.raises(ValueError, match="62"):
        run(Asset.ETH, Source.SYNTHETIC, constant[:-1])
    with pytest.raises(ValueError, match="contiguous"):
        run(Asset.ETH, Source.SYNTHETIC, (*constant[:60], constant[61], constant[61]))


@given(
    st.integers(min_value=0, max_value=1439),
    st.lists(st.integers(min_value=1, max_value=10_000), min_size=3, max_size=25),
)
def test_forecasts_match_every_available_prefix(start: int, future: list[int]) -> None:
    observations = tape([*range(100, 161), *future], start)
    functions: tuple[Callable[[Sequence[MinuteClose]], tuple[tuple[Forecast, Forecast], ...]], ...] = (
        hourly_seasonality_forecasts,
        phase_seasonality_forecasts,
    )
    for forecast in functions:
        full = forecast(observations)
        for size in range(61, len(observations) + 1):
            assert forecast(observations[:size]) == full[: size - 60]
