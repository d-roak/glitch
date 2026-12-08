from dataclasses import replace
from decimal import Decimal, localcontext
from math import log, sqrt

import pytest
from glitch.models.volatility import (
    Asset,
    MinuteClose,
    Source,
    benchmark,
    forecasts,
)
from hypothesis import given
from hypothesis import strategies as st

D = Decimal


def closes(count: int = 64) -> tuple[MinuteClose, ...]:
    return tuple(MinuteClose(index * 60_000, D(100 + index * 3)) for index in range(count))


def test_constant_price_increments_and_sigma_scaling() -> None:
    trailing, ewma = forecasts(closes())[0]
    assert trailing.variance == pytest.approx(9)
    assert ewma.variance == pytest.approx(9)
    assert trailing.sigma == D(str(sqrt(9 / 60)))


@given(st.lists(st.integers(min_value=1, max_value=10_000), min_size=3, max_size=30))
def test_every_prefix_has_identical_complete_forecasts(tail: list[int]) -> None:
    observations = closes(61) + tuple(
        MinuteClose(index * 60_000, D(price)) for index, price in enumerate(tail, start=61)
    )
    full = forecasts(observations)
    for count in range(61, len(observations) + 1):
        assert forecasts(observations[:count]) == full[: count - 60]


def test_jump_is_scored_before_either_estimator_sees_it() -> None:
    observations = closes()[:61] + (MinuteClose(61 * 60_000, D(310)),)
    report = benchmark(Asset.BTC, Source.SYNTHETIC, observations)
    assert report.asset is Asset.BTC
    assert len(report.trials) == 2
    for trial in report.trials:
        assert trial.scored == 1
        assert trial.qlike == pytest.approx(log(9) + 900 / 9)
        assert trial.mse == pytest.approx((900 - 9) ** 2)
    trailing, ewma = forecasts(observations)[1]
    assert trailing.variance == pytest.approx((59 * 9 + 900) / 60)
    assert ewma.variance == pytest.approx(0.94 * 9 + 0.06 * 900)


def test_flat_forecasts_remain_in_ledger_and_zero_targets_are_valid() -> None:
    flat = tuple(MinuteClose(index * 60_000, D(100)) for index in range(62))
    report = benchmark(Asset.ETH, Source.SYNTHETIC, flat)
    for trial in report.trials:
        assert (trial.scored, trial.zero_variance, trial.qlike, trial.mse) == (0, 1, None, None)
    observations = closes(61) + (MinuteClose(61 * 60_000, D(280)),)
    assert benchmark(Asset.SOL, Source.SYNTHETIC, observations).trials[0].qlike == pytest.approx(log(9))


@pytest.mark.parametrize("price", [D("NaN"), D(0), D("-1"), D("1e13"), D("100.000000000000001")])
def test_bad_prices_are_rejected(price: Decimal) -> None:
    with pytest.raises(ValueError, match="price"):
        MinuteClose(0, price)


@pytest.mark.parametrize("timestamp", [0, 120_000])
def test_duplicate_or_gapped_minutes_are_rejected(timestamp: int) -> None:
    observations = closes()
    with pytest.raises(ValueError, match="contiguous"):
        forecasts((observations[0], replace(observations[1], as_of_ms=timestamp), *observations[2:]))


def test_report_requires_a_future_outcome() -> None:
    with pytest.raises(ValueError, match="62"):
        benchmark(Asset.BTC, Source.SYNTHETIC, closes(61))


def test_unpaired_row_is_excluded_for_both_trials() -> None:
    observations = (MinuteClose(0, D(99)),) + tuple(MinuteClose(index * 60_000, D(100)) for index in range(1, 63))
    report = benchmark(Asset.BTC, Source.HYPERLIQUID, observations)
    assert report.source == "hyperliquid_settlement_proxy"
    assert report.evidence == "exploratory"
    assert [trial.scored for trial in report.trials] == [1, 1]
    assert [trial.zero_variance for trial in report.trials] == [1, 0]


def test_forecast_does_not_depend_on_callers_decimal_context() -> None:
    observations = tuple(MinuteClose(index * 60_000, D(100 + index * 13)) for index in range(63))
    expected = forecasts(observations)
    with localcontext(prec=1):
        assert forecasts(observations) == expected
