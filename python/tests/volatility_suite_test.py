from decimal import Decimal

import pytest
from glitch.models import volatility as vol
from glitch.models.volatility import Asset, Estimator, MinuteOHLC, Source

CANDIDATES = (
    Estimator.EWMA,
    Estimator.BIPOWER,
    Estimator.MINRV,
    Estimator.MEDRV,
    Estimator.PARKINSON,
    Estimator.GARMAN_KLASS,
    Estimator.ROGERS_SATCHELL,
    Estimator.YANG_ZHANG,
    Estimator.HOURLY_SEASONALITY,
    Estimator.PHASE_SEASONALITY,
    Estimator.HAR,
)


def _bars(*, flat: bool = False) -> list[MinuteOHLC]:
    prices = [Decimal(1000 + (0 if flat else i + i % 7)) for i in range(120)]
    return [
        MinuteOHLC(
            i * vol.MINUTE_MS,
            close,
            max(opening, close) + (0 if flat else 1),
            min(opening, close) - (0 if flat else 1),
            opening,
        )
        for i, close in enumerate(prices)
        for opening in [prices[max(0, i - 1)]]
    ]


def test_suite_keeps_each_frozen_comparison_and_its_own_control() -> None:
    bars = _bars()
    report = vol.benchmark_suite(Asset.ETH, Source.HYPERLIQUID, bars)
    standalone = (
        vol.benchmark,
        vol.benchmark_bipower,
        vol.benchmark_minrv,
        vol.benchmark_medrv,
        vol.benchmark_parkinson,
        vol.benchmark_garman_klass,
        vol.benchmark_rogers_satchell,
        vol.benchmark_yang_zhang,
        vol.benchmark_hourly_seasonality,
        vol.benchmark_phase_seasonality,
        vol.benchmark_har,
    )
    assert report.declaration == (Estimator.TRAILING, *CANDIDATES)
    assert set(report.declaration) == set(Estimator)
    assert report.comparisons == tuple(run(Asset.ETH, Source.HYPERLIQUID, bars) for run in standalone)
    for result in report.comparisons[:-1]:
        assert result.evidence == "exploratory"
        assert result.first_forecast_ms == 60 * vol.MINUTE_MS
        assert result.last_target_ms == 119 * vol.MINUTE_MS
        assert result.paired is not None
        assert result.paired.qlike.interval_95 is not None
        assert result.paired.mse.interval_95 is not None
    har = report.comparisons[-1]
    assert har.paired is None
    assert har.trials[1].unavailable == 59


def test_suite_retains_trials_when_every_forecast_is_zero() -> None:
    report = vol.benchmark_suite(Asset.BTC, Source.SYNTHETIC, _bars(flat=True))
    assert tuple(result.trials[1].estimator for result in report.comparisons) == CANDIDATES
    for result in report.comparisons[:-1]:
        assert result.paired is None
        for trial in result.trials:
            assert trial.zero_variance == 59
            assert trial.scored == 0
            assert trial.qlike is trial.mse is None
    control, har = report.comparisons[-1].trials
    assert control.zero_variance == har.unavailable == 59
    assert har.zero_variance == har.scored == 0


def test_suite_rejects_missing_minutes_before_scoring() -> None:
    bars = _bars()
    del bars[75]
    with pytest.raises(ValueError, match="contiguous"):
        vol.benchmark_suite(Asset.SOL, Source.SYNTHETIC, bars)
