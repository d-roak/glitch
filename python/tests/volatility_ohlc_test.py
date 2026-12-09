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
    garman_klass_forecasts,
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
