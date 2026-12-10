from dataclasses import replace
from decimal import Decimal
from math import log, sqrt

import pytest
from glitch.models.volatility import (
    MINUTE_MS,
    Asset,
    MinuteOHLC,
    Source,
    benchmark_garman_klass,
    benchmark_rogers_satchell,
    benchmark_yang_zhang,
    garman_klass_forecasts,
    rogers_satchell_forecasts,
    yang_zhang_forecasts,
)

D = Decimal


def bars(count: int) -> tuple[MinuteOHLC, ...]:
    return tuple(
        MinuteOHLC(index * MINUTE_MS, D(100 + index * 3), D(102 + index * 3), D(98 + index * 3), D(99 + index * 3))
        for index in range(count)
    )


@pytest.mark.parametrize("opening", [D(97), D(103), D("NaN"), D("100.0000000000000000001")])
def test_ohlc_rejects_bad_open(opening: Decimal) -> None:
    with pytest.raises(ValueError):
        replace(bars(1)[0], open=opening)


def test_garman_klass_rejects_gapped_or_duplicate_bars() -> None:
    tape = bars(63)
    for malformed in ((*tape[:61], tape[62]), (*tape[:61], tape[60], *tape[61:])):
        with pytest.raises(ValueError, match="contiguous"):
            benchmark_garman_klass(Asset.BTC, Source.SYNTHETIC, malformed)


def test_garman_klass_forecasts_are_prefix_invariant() -> None:
    tape = tuple(replace(bar, open=bar.low + D(index % 5)) for index, bar in enumerate(bars(105)))
    expected = garman_klass_forecasts(tape)
    for end in range(len(tape) + 1):
        assert garman_klass_forecasts(tape[:end]) == expected[: max(0, end - 60)]


def test_garman_klass_uses_bar_open_and_scores_next_close() -> None:
    tape = bars(62)
    target = replace(tape[-1], high=D(1000), price=D(290))
    expected = 8 - (2 * log(2) - 1)
    control, candidate = garman_klass_forecasts(tape)[0]
    assert control.variance == 9
    assert candidate.estimator.value == "garman_klass_arithmetic_60@1"
    assert candidate.variance == pytest.approx(expected)
    assert isinstance(candidate.sigma, Decimal)
    assert float(candidate.sigma) == pytest.approx(sqrt(expected / 60))

    report = benchmark_garman_klass(Asset.ETH, Source.HYPERLIQUID, (*tape[:-1], target))
    assert report.source is Source.HYPERLIQUID
    assert report.first_forecast_ms == tape[-2].as_of_ms
    assert report.last_target_ms == target.as_of_ms
    baseline, trial = report.trials
    assert baseline.scored == trial.scored == 1
    assert trial.qlike == pytest.approx(log(expected) + 100 / expected)
    assert trial.mse == pytest.approx((100 - expected) ** 2)
    assert report.paired is not None
    assert report.paired.mse.mean_difference == pytest.approx((100 - expected) ** 2 - (100 - 9) ** 2)


def test_garman_klass_preserves_zero_trial_and_rolls_off_old_bars() -> None:
    tape = tuple(replace(bar, high=bar.price, low=bar.price, open=bar.price) for bar in bars(63))
    anchor = replace(tape[0], high=D(200))
    wide = replace(tape[1], high=tape[1].price + D(6))
    report = benchmark_garman_klass(Asset.SOL, Source.SYNTHETIC, (anchor, wide, *tape[2:]))
    control, trial = report.trials
    assert control.scored == trial.scored == 1
    assert trial.zero_variance == 1
    assert trial.mse == pytest.approx((9 - 18 / 60) ** 2)

    flat_ranges = benchmark_garman_klass(Asset.SOL, Source.SYNTHETIC, tape)
    assert flat_ranges.trials[1].scored == 0
    assert flat_ranges.trials[1].zero_variance == 2
    assert flat_ranges.paired is None


def test_rogers_satchell_rejects_noncontiguous_bars() -> None:
    tape = bars(63)
    with pytest.raises(ValueError, match="contiguous"):
        benchmark_rogers_satchell(Asset.BTC, Source.SYNTHETIC, (*tape[:61], tape[62]))


def test_rogers_satchell_forecasts_are_prefix_invariant() -> None:
    tape = tuple(replace(bar, open=bar.low + D(index % 5)) for index, bar in enumerate(bars(105)))
    expected = rogers_satchell_forecasts(tape)
    for end in range(len(tape) + 1):
        assert rogers_satchell_forecasts(tape[:end]) == expected[: max(0, end - 60)]


def test_rogers_satchell_scores_the_next_close() -> None:
    tape = bars(62)
    target = replace(tape[-1], high=D(1000), price=D(290))
    fixture = (*tape[:-1], target)
    # (102 - 100) * (102 - 99) + (98 - 100) * (98 - 99)
    control, candidate = rogers_satchell_forecasts(fixture)[0]
    assert control.variance == 9
    assert candidate.estimator.value == "rogers_satchell_arithmetic_60@1"
    assert candidate.variance == 8
    assert candidate.sigma == D(str(sqrt(8 / 60)))

    report = benchmark_rogers_satchell(Asset.ETH, Source.HYPERLIQUID, fixture)
    assert report.source is Source.HYPERLIQUID
    assert report.first_forecast_ms == tape[-2].as_of_ms
    assert report.last_target_ms == target.as_of_ms
    baseline, trial = report.trials
    assert baseline.scored == trial.scored == 1
    assert trial.qlike == pytest.approx(log(8) + 100 / 8)
    assert trial.mse == (100 - 8) ** 2
    assert report.paired is not None
    assert report.paired.mse.mean_difference == (100 - 8) ** 2 - (100 - 9) ** 2


def test_rogers_satchell_retains_zero_variance_after_first_bar_rolls_out() -> None:
    tape = tuple(replace(bar, open=bar.low, high=bar.price) for bar in bars(63))
    # A monotone low-to-high path contributes zero even with a nonzero range.
    anchor = replace(tape[0], high=D(200))
    wide = replace(tape[1], high=tape[1].price + D(6))
    report = benchmark_rogers_satchell(Asset.SOL, Source.SYNTHETIC, (anchor, wide, *tape[2:]))
    control, trial = report.trials
    assert control.scored == trial.scored == 1
    assert trial.zero_variance == 1
    assert trial.mse == pytest.approx((9 - 48 / 60) ** 2)

    unscored = benchmark_rogers_satchell(Asset.SOL, Source.SYNTHETIC, tape)
    assert unscored.trials[1].scored == 0
    assert unscored.trials[1].zero_variance == 2
    assert unscored.paired is None


def test_yang_zhang_rejects_noncontiguous_or_short_input() -> None:
    tape = bars(63)
    with pytest.raises(ValueError, match="contiguous"):
        benchmark_yang_zhang(Asset.BTC, Source.SYNTHETIC, (*tape[:61], tape[62]))
    with pytest.raises(ValueError, match="at least 62"):
        benchmark_yang_zhang(Asset.BTC, Source.SYNTHETIC, tape[:61])


def test_yang_zhang_centers_gaps_and_bodies_and_scores_next_close() -> None:
    previous = D(100)
    tape = [MinuteOHLC(0, previous, D(200), D(50), D(90))]
    for minute in range(1, 61):
        opening = previous + D(3 + 4 * (-1) ** minute)
        close = opening + D(2 * (-1) ** (minute // 2))
        tape.append(MinuteOHLC(minute * MINUTE_MS, close, max(opening, close) + 1, min(opening, close) - 1, opening))
        previous = close
    target = previous + 10
    tape.append(MinuteOHLC(61 * MINUTE_MS, target, target, target, target))

    weight = 0.34 / (1.34 + 61 / 59)
    expected = 960 / 59 + weight * (240 / 59) + (1 - weight) * 6
    control, candidate = yang_zhang_forecasts(tape)[0]
    assert candidate.estimator.value == "yang_zhang_arithmetic_60@1"
    assert candidate.variance == pytest.approx(expected)
    assert candidate.sigma is not None
    assert float(candidate.sigma) == pytest.approx(sqrt(expected / 60))

    report = benchmark_yang_zhang(Asset.ETH, Source.HYPERLIQUID, tape)
    assert report.source is Source.HYPERLIQUID
    assert report.first_forecast_ms == tape[-2].as_of_ms
    assert report.last_target_ms == tape[-1].as_of_ms
    baseline, trial = report.trials
    assert baseline.scored == trial.scored == 1
    assert trial.qlike == pytest.approx(log(expected) + 100 / expected)
    assert trial.mse == pytest.approx((100 - expected) ** 2)
    assert report.paired is not None
    assert report.paired.mse.mean_difference == pytest.approx((100 - expected) ** 2 - (100 - control.variance) ** 2)


def test_yang_zhang_is_prefix_invariant_and_rolls_off_opening_jump() -> None:
    anchor = MinuteOHLC(0, D(100), D(100), D(100), D(100))
    level = MinuteOHLC(MINUTE_MS, D(106), D(106), D(106), D(106))
    tape = (anchor, *(replace(level, as_of_ms=index * MINUTE_MS) for index in range(1, 64)))
    expected = yang_zhang_forecasts(tape)
    for end in range(len(tape) + 1):
        assert yang_zhang_forecasts(tape[:end]) == expected[: max(0, end - 60)]
    assert expected[0][1].variance == pytest.approx(36 / 60)
    assert expected[1][1].variance == 0
    report = benchmark_yang_zhang(Asset.SOL, Source.SYNTHETIC, tape)
    assert report.trials[1].scored == 1
    assert report.trials[1].zero_variance == 2
