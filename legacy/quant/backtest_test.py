from __future__ import annotations

from decimal import Decimal
from math import nan

import pytest

from quant.backtest import interval_funding_rates, run_backtest
from quant.data import Candle, Funding


def candles(prices: list[float]) -> tuple[Candle, ...]:
    return tuple(
        Candle(
            i * 3600000,
            (i + 1) * 3600000,
            Decimal(str(p)),
            Decimal(str(p)),
            Decimal(str(p)),
            Decimal(str(p)),
            Decimal(1),
            1,
        )
        for i, p in enumerate(prices)
    )


def test_signal_cannot_earn_return_before_it_exists() -> None:
    result = run_backtest(candles([100, 200, 200]), [0, 1, -1], periods_per_year=8760, fee_bps=0, slippage_bps=0)
    assert result.total_return == 0


def test_charges_entry_exit_fees_slippage_and_long_funding() -> None:
    result = run_backtest(
        candles([100, 110]), [1, 0], periods_per_year=8760, fee_bps=10, slippage_bps=10, funding_rates=[0.01]
    )
    assert result.equity == pytest.approx((1, 1.0858))


def test_short_receives_positive_funding() -> None:
    result = run_backtest(
        candles([100, 100]), [-1, 0], periods_per_year=8760, fee_bps=0, slippage_bps=0, funding_rates=[0.01]
    )
    assert result.total_return == pytest.approx(0.01)


def test_flat_strategy_does_not_pay_funding() -> None:
    result = run_backtest(
        candles([100, 110]), [0, 0], periods_per_year=8760, fee_bps=10, slippage_bps=10, funding_rates=[0.5]
    )
    assert result.equity == (1, 1)


def test_drawdown_counts_initial_capital_and_sharpe_single_period_is_zero() -> None:
    result = run_backtest(candles([100, 90]), [1, 0], periods_per_year=8760, fee_bps=0, slippage_bps=0)
    assert (result.max_drawdown, result.sharpe) == pytest.approx((-0.1, 0))


@pytest.mark.parametrize(
    "prices,signals", [([], []), ([100], [0]), ([100, 110], [0]), ([100, 110], [2, 0]), ([100, 110], [nan, 0])]
)
def test_rejects_invalid_series(prices: list[float], signals: list[float]) -> None:
    with pytest.raises(ValueError):
        run_backtest(candles(prices), signals, periods_per_year=8760, fee_bps=0, slippage_bps=0)


@pytest.mark.parametrize(
    "annualization,fee,slippage", [(0, 0, 0), (nan, 0, 0), (1, -1, 0), (1, 0, -1), (1, nan, 0), (1, 5000, 5000)]
)
def test_rejects_invalid_costs(annualization: float, fee: float, slippage: float) -> None:
    with pytest.raises(ValueError):
        run_backtest(candles([100, 110]), [1, 0], periods_per_year=annualization, fee_bps=fee, slippage_bps=slippage)


@pytest.mark.parametrize("rates", [[], [0, 0], [nan]])
def test_rejects_unaligned_or_invalid_funding(rates: list[float]) -> None:
    with pytest.raises(ValueError):
        run_backtest(candles([100, 110]), [1, 0], periods_per_year=8760, fee_bps=0, slippage_bps=0, funding_rates=rates)


def test_rejects_bankruptcy() -> None:
    with pytest.raises(ValueError, match="insolvent"):
        run_backtest(candles([100, 210]), [-1, 0], periods_per_year=8760, fee_bps=0, slippage_bps=0)


def test_rejects_rebalance_bankruptcy_before_future_gain() -> None:
    with pytest.raises(ValueError, match="insolvent"):
        run_backtest(candles([100, 100, 1000]), [-1, 1, 0], periods_per_year=8760, fee_bps=6000, slippage_bps=0)


@pytest.mark.parametrize("price", [0, -1, float("nan"), float("inf")])
def test_rejects_invalid_close(price: float) -> None:
    with pytest.raises(ValueError, match="finite positive"):
        run_backtest(candles([100, price]), [1, 0], periods_per_year=8760, fee_bps=0, slippage_bps=0)


def test_rejects_unordered_bars() -> None:
    with pytest.raises(ValueError, match="contiguous"):
        run_backtest(tuple(reversed(candles([100, 110]))), [1, 0], periods_per_year=8760, fee_bps=0, slippage_bps=0)


def test_rebalance_cost_tracks_drifted_position() -> None:
    result = run_backtest(candles([100, 200, 200]), [0.5, 0.5, 0], periods_per_year=8760, fee_bps=100, slippage_bps=0)
    # Buy 0.5, fee .005; equity 1.495; sell .2525 to target .7475,
    # fee .002525; final sell .7475 costs .007475.
    assert result.equity[-1] == pytest.approx(1.485)


def test_funding_mapping_excludes_entry_boundary_and_includes_exit() -> None:
    bars = candles([100, 100, 100])
    settlements = tuple(Funding(t, Decimal("0.01"), Decimal(0)) for t in [3600000, 7200000, 10800000])
    assert interval_funding_rates(bars, settlements) == pytest.approx((0.01, 0.01))
