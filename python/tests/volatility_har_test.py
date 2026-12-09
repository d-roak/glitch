from decimal import Decimal
from random import Random

import pytest
from glitch.models import volatility as vol
from glitch.models.volatility import Asset, Estimator, MinuteClose, Source


def _closes(count: int, *, constant: bool = False) -> list[MinuteClose]:
    rng = Random(74)
    price = 100_000
    closes = [MinuteClose(0, Decimal(price))]
    for minute in range(1, count):
        price += 2 if constant else rng.randint(1, 2 + minute // 30)
        closes.append(MinuteClose(minute * vol.MINUTE_MS, Decimal(price)))
    return closes


@pytest.mark.parametrize("cut", [61, 1441, 1501, 1550, 1599])
def test_har_prefix_is_invariant(cut: int) -> None:
    closes = _closes(1600)
    full = vol.har_forecasts(closes)
    assert vol.har_forecasts(closes[:cut]) == full[: cut - 60]
    assert all(candidate is None for _, candidate in full[:1440])
    assert full[1440][1] is not None


def test_har_scores_only_the_following_change_with_shared_control_coverage() -> None:
    closes = _closes(1502)
    control, candidate = vol.har_forecasts(closes)[-2]
    assert candidate is not None
    assert candidate.as_of_ms == closes[-2].as_of_ms
    assert control == vol.forecasts(closes)[-2][0]
    assert candidate.sigma is not None
    assert float(candidate.sigma) ** 2 * 60 == pytest.approx(candidate.variance)
    report = vol.benchmark_har(Asset.SOL, Source.SYNTHETIC, closes)
    target = float(closes[-1].price - closes[-2].price) ** 2
    assert report.trials[0].scored == report.trials[1].scored == 1
    assert report.trials[1].unavailable == 1440
    assert report.trials[0].mse == (target - control.variance) ** 2
    assert report.trials[1].mse == (target - candidate.variance) ** 2


def test_har_can_score_a_zero_realized_change() -> None:
    closes = _closes(1501)
    closes.append(MinuteClose(1501 * vol.MINUTE_MS, closes[-1].price))
    report = vol.benchmark_har(Asset.ETH, Source.SYNTHETIC, closes)
    assert report.trials[0].scored == report.trials[1].scored == 1


def test_har_constant_path_has_no_identifiable_fit_and_stays_in_report() -> None:
    report = vol.benchmark_har(Asset.BTC, Source.SYNTHETIC, _closes(1510, constant=True))
    trial = report.trials[1]
    assert trial.estimator == Estimator.HAR
    assert trial.scored == trial.zero_variance == 0
    assert trial.unavailable == 1449
    assert trial.qlike is trial.mse is None
    assert report.paired is None


def test_har_rejects_missing_minutes_even_during_warmup() -> None:
    closes = _closes(80)
    del closes[30]
    with pytest.raises(ValueError, match="contiguous"):
        vol.har_forecasts(closes)


def test_expanding_least_squares_recovers_known_coefficients() -> None:
    fit = vol._HarFit()
    rng = Random(42)
    for _ in range(60):
        x, y, z = (rng.uniform(-2, 2) for _ in range(3))
        fit.update((1.0, x, y, z), 2 + 3 * x - 4 * y + 5 * z)
    assert fit.predict((1.0, 0.5, 2.0, -0.5)) == pytest.approx(-7.0)
