from dataclasses import replace
from decimal import Decimal
from math import log, sqrt

import pytest
from glitch.models.volatility import (
    MINUTE_MS,
    Asset,
    MinuteRange,
    Source,
    benchmark_parkinson,
    parkinson_forecasts,
)

D = Decimal


def ranges(count: int = 105) -> tuple[MinuteRange, ...]:
    return tuple(
        MinuteRange(index * MINUTE_MS, D(100 + index * 3), D(102 + index * 3), D(98 + index * 3))
        for index in range(count)
    )


@pytest.mark.parametrize(("high", "low"), [(99, 98), (102, 101), (102, 103), (102, 0), (102, "NaN")])
def test_range_rejects_bad_extrema(high: int, low: int | str) -> None:
    with pytest.raises(ValueError):
        MinuteRange(0, D(100), D(high), D(low))


def test_range_rejects_gapped_or_duplicate_bars() -> None:
    tape = ranges()
    for malformed in ((*tape[:61], *tape[62:]), (*tape[:61], tape[60], *tape[61:])):
        with pytest.raises(ValueError, match="contiguous"):
            benchmark_parkinson(Asset.BTC, Source.SYNTHETIC, malformed)


def test_parkinson_forecasts_are_prefix_invariant() -> None:
    tape = ranges()
    varied = tuple(replace(bar, high=bar.high + D(index % 7)) for index, bar in enumerate(tape))
    expected = parkinson_forecasts(varied)
    for end in range(60, len(varied) + 1):
        assert parkinson_forecasts(varied[:end]) == expected[: max(0, end - 60)]


def test_parkinson_scores_the_next_close_change_in_price_units() -> None:
    tape = ranges(62)
    target = replace(tape[-1], price=D(290), high=D(1000), low=D(280))
    control, candidate = parkinson_forecasts(tape)[0]
    expected = 16 / (4 * log(2))
    assert control.variance == 9
    assert candidate.estimator.value == "parkinson_arithmetic_60@1"
    assert candidate.variance == pytest.approx(expected)
    assert float(candidate.sigma or 0) == pytest.approx(sqrt(expected / 60))

    report = benchmark_parkinson(Asset.BTC, Source.HYPERLIQUID, (*tape[:-1], target))
    assert report.source is Source.HYPERLIQUID
    assert report.first_forecast_ms == tape[-2].as_of_ms
    assert report.last_target_ms == target.as_of_ms
    baseline, trial = report.trials
    assert baseline.scored == trial.scored == 1
    assert trial.qlike == pytest.approx(log(expected) + 100 / expected)
    assert trial.mse == pytest.approx((100 - expected) ** 2)
    assert report.paired is not None
    assert report.paired.mse.mean_difference == pytest.approx((100 - expected) ** 2 - (100 - 9) ** 2)


def test_parkinson_preserves_zero_trial_and_rolls_off_old_ranges() -> None:
    tape = tuple(MinuteRange(bar.as_of_ms, bar.price, bar.price, bar.price) for bar in ranges(63))
    # The first bar anchors the close changes and contributes no range.
    anchor = replace(tape[0], high=D(200))
    wide = replace(tape[1], high=tape[1].price + D(6))
    report = benchmark_parkinson(Asset.SOL, Source.SYNTHETIC, (anchor, wide, *tape[2:]))
    control, trial = report.trials
    assert control.scored == trial.scored == 1
    assert trial.zero_variance == 1
    assert trial.mse == pytest.approx((9 - 36 / (60 * 4 * log(2))) ** 2)

    flat_ranges = benchmark_parkinson(Asset.SOL, Source.SYNTHETIC, tape)
    assert flat_ranges.trials[1].zero_variance == 2
    assert flat_ranges.trials[1].scored == 0
    assert flat_ranges.trials[1].mse is None
    assert flat_ranges.paired is None
