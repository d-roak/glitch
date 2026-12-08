from collections.abc import Callable, Sequence
from dataclasses import replace
from decimal import Decimal, localcontext
from math import erfc, log, pi, sqrt

import pytest
from glitch.models.volatility import (
    MINUTE_MS,
    Asset,
    Benchmark,
    Forecast,
    MinuteClose,
    Source,
    benchmark,
    benchmark_bipower,
    benchmark_medrv,
    benchmark_minrv,
    bipower_forecasts,
    forecasts,
    medrv_forecasts,
    minrv_forecasts,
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
    for forecast in (forecasts, bipower_forecasts, minrv_forecasts, medrv_forecasts):
        full = forecast(observations)
        for count in range(61, len(observations) + 1):
            assert forecast(observations[:count]) == full[: count - 60]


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


def test_paired_loss_comparison_preserves_minute_spacing() -> None:
    prices = [100] * 61
    # The isolated jump leaves the trailing window after 60 minutes, creating
    # a gap in the common sample before the later varying-price segment.
    prices.extend([103] * 65)
    prices.extend(103 + (index % 7) for index in range(50))
    tape = tuple(MinuteClose(index * MINUTE_MS, Decimal(price)) for index, price in enumerate(prices))
    report = benchmark(Asset.BTC, Source.SYNTHETIC, tape)
    assert report.paired is not None
    trailing, ewma = report.trials
    assert ewma.qlike is not None and trailing.qlike is not None
    assert ewma.mse is not None and trailing.mse is not None
    assert report.paired.scored == trailing.scored == ewma.scored == 108
    assert report.paired.qlike.mean_difference == pytest.approx(ewma.qlike - trailing.qlike)
    assert report.paired.mse.mean_difference == pytest.approx(ewma.mse - trailing.mse)
    differences: dict[int, float] = {}
    for minute, (control, candidate) in enumerate(forecasts(tape)[:-1], start=60):
        if control.variance and candidate.variance:
            target = (prices[minute + 1] - prices[minute]) ** 2
            differences[minute] = (target - candidate.variance) ** 2 - (target - control.variance) ** 2

    # Bartlett's weighted covariance sum equals the sum of squared six-minute
    # rolling sums divided by six, including the zero-padded boundaries.
    average = sum(differences.values()) / len(differences)
    centered = {minute: loss - average for minute, loss in differences.items()}
    variance_sum = (
        sum(
            sum(centered.get(minute + offset, 0) for offset in range(6)) ** 2
            for minute in range(min(centered) - 5, max(centered) + 1)
        )
        / 6
    )
    standard_error = sqrt(variance_sum) / len(centered)
    statistic = average / standard_error
    assert report.paired.mse.dm_statistic == pytest.approx(statistic)
    assert report.paired.mse.p_value == pytest.approx(erfc(abs(statistic) / sqrt(2)))
    assert report.paired.mse.interval_95 == pytest.approx(
        (average - 1.959964 * standard_error, average + 1.959964 * standard_error)
    )

    for result in (report.paired.qlike, report.paired.mse):
        assert result.interval_95 is not None
        assert result.dm_statistic is not None
        low, high = result.interval_95
        assert low < result.mean_difference < high


def test_paired_interval_is_unavailable_for_short_or_degenerate_samples() -> None:
    short = benchmark(Asset.BTC, Source.SYNTHETIC, closes())
    assert short.paired is not None
    assert short.paired.qlike.interval_95 is None
    assert short.paired.qlike.dm_statistic is None
    constant = benchmark(Asset.ETH, Source.SYNTHETIC, closes(100))
    assert constant.paired is not None
    assert constant.paired.mse.mean_difference == 0
    assert constant.paired.mse.interval_95 is None
    assert constant.paired.mse.dm_statistic is None
    flat = tuple(MinuteClose(index * MINUTE_MS, Decimal(100)) for index in range(100))
    assert benchmark(Asset.SOL, Source.SYNTHETIC, flat).paired is None


def test_bipower_uses_all_59_adjacent_products_and_preserves_sigma_units() -> None:
    trailing, bipower = bipower_forecasts(closes(61))[0]
    assert trailing.variance == 9
    assert bipower.estimator.value == "bipower_60@1"
    assert bipower.variance == pytest.approx(pi * 9 / 2)
    assert bipower.sigma is not None
    assert float(bipower.sigma) == pytest.approx(sqrt(pi * 9 / 120))


def test_bipower_ignores_a_single_jump_among_zero_changes() -> None:
    tape = tuple(MinuteClose(index * MINUTE_MS, D(100 if index < 30 else 130)) for index in range(63))
    trailing, bipower = bipower_forecasts(tape)[0]
    assert trailing.variance == 15
    assert bipower.variance == 0
    assert bipower.sigma is None
    report = benchmark_bipower(Asset.ETH, Source.SYNTHETIC, tape)
    assert [(trial.scored, trial.zero_variance, trial.qlike, trial.mse) for trial in report.trials] == [
        (0, 0, None, None),
        (0, 2, None, None),
    ]
    assert report.paired is None


def test_bipower_scores_next_minute_and_drops_pairs_outside_the_window() -> None:
    tape = tuple(
        MinuteClose(index * MINUTE_MS, D(price))
        for index, price in enumerate([100, 103, 101] + [101] * 58 + [111, 111])
    )
    first, second, _ = bipower_forecasts(tape)
    expected = pi * 6 / (2 * 59)
    assert first[1].variance == pytest.approx(expected)
    assert second[1].variance == 0

    report = benchmark_bipower(Asset.SOL, Source.HYPERLIQUID, tape)
    control, candidate = report.trials
    assert candidate.scored == control.scored == 1
    assert candidate.zero_variance == 1
    assert candidate.qlike == pytest.approx(log(expected) + 100 / expected)
    assert candidate.mse == pytest.approx((100 - expected) ** 2)
    assert report.paired is not None
    assert report.paired.scored == 1
    assert report.paired.qlike.mean_difference == pytest.approx(
        log(expected) + 100 / expected - log(13 / 60) - 100 / (13 / 60)
    )


def test_bipower_rejects_gapped_history() -> None:
    tape = closes(64)
    with pytest.raises(ValueError, match="contiguous"):
        benchmark_bipower(Asset.BTC, Source.SYNTHETIC, (*tape[:61], *tape[62:]))


@pytest.mark.parametrize(
    ("forecast", "run_benchmark", "trial_id", "scale", "neighbors"),
    [
        (minrv_forecasts, benchmark_minrv, "minrv_60@1", pi / (pi - 2), 59),
        (medrv_forecasts, benchmark_medrv, "medrv_60@1", pi / (6 - 4 * sqrt(3) + pi), 58),
    ],
)
def test_truncated_variance(
    forecast: Callable[[Sequence[MinuteClose]], tuple[tuple[Forecast, Forecast], ...]],
    run_benchmark: Callable[[Asset, Source, Sequence[MinuteClose]], Benchmark],
    trial_id: str,
    scale: float,
    neighbors: int,
) -> None:
    candidate = forecast(closes(61))[0][1]
    assert candidate.estimator.value == trial_id
    assert candidate.variance == pytest.approx(scale * 9)
    assert candidate.sigma == D(str(sqrt(candidate.variance / 60)))

    # Absolute changes 0, 3, 2, 0, ... give one nonzero pair minimum
    # (2) and two nonzero triple medians (2, 2).
    tape = tuple(
        MinuteClose(index * MINUTE_MS, D(price))
        for index, price in enumerate([100, 100, 103, 101] + [101] * 57 + [111])
    )
    expected = scale * (4 if neighbors == 59 else 8) / neighbors
    report = run_benchmark(Asset.SOL, Source.HYPERLIQUID, tape)
    control, trial = report.trials
    assert control.scored == trial.scored == 1
    assert trial.qlike == pytest.approx(log(expected) + 100 / expected)
    assert trial.mse == pytest.approx((100 - expected) ** 2)
    assert report.paired is not None
    assert report.paired.scored == 1

    with pytest.raises(ValueError, match="contiguous"):
        run_benchmark(Asset.SOL, Source.SYNTHETIC, (*tape[:60], *tape[61:], tape[-1]))

    jump = tuple(MinuteClose(index * MINUTE_MS, D(100 if index < 30 else 130)) for index in range(63))
    assert forecast(jump)[0][0].variance == 15
    assert forecast(jump)[0][1].variance == 0
    report = run_benchmark(Asset.ETH, Source.SYNTHETIC, jump)
    assert report.trials[1].zero_variance == 2
    assert report.trials[1].scored == 0
    assert report.trials[1].qlike is None
    assert report.trials[1].mse is None
    assert report.paired is None
