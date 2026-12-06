"""Close-to-close research accounting; never submits orders."""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from math import isfinite, sqrt
from statistics import mean, stdev

from quant.data import Candle, Funding


@dataclass(frozen=True)
class BacktestResult:
    equity: tuple[float, ...]
    period_returns: tuple[float, ...]
    total_return: float
    max_drawdown: float
    sharpe: float
    turnover: float


def validate_candles(candles: Sequence[Candle]) -> None:
    """Reject invalid close prices and discontinuous, unordered bar intervals."""
    if not candles:
        raise ValueError("expected at least one candle")
    duration = candles[0].end_ms - candles[0].start_ms
    if duration <= 0:
        raise ValueError("expected positive candle duration")
    for i, candle in enumerate(candles):
        if not isfinite(float(candle.close)) or candle.close <= 0:
            raise ValueError("expected finite positive close prices")
        if candle.end_ms - candle.start_ms != duration:
            raise ValueError("expected equal candle durations")
        if i and candle.start_ms != candles[i - 1].end_ms:
            raise ValueError("expected contiguous candles in chronological order")


def interval_funding_rates(candles: Sequence[Candle], funding: Sequence[Funding]) -> tuple[float, ...]:
    """Sum rates in each (previous close, current close] holding interval.

    Dataset validation must establish funding coverage before calling this helper.
    This aggregation approximates settlement notional using the entry close.
    """
    validate_candles(candles)
    if len(candles) < 2:
        raise ValueError("expected at least 2 candles")
    for i, event in enumerate(funding):
        if not isfinite(float(event.rate)):
            raise ValueError("expected finite funding rates")
        if i and event.time_ms <= funding[i - 1].time_ms:
            raise ValueError("expected unique chronological funding timestamps")
    rates = [0.0] * (len(candles) - 1)
    interval = 0
    for event in funding:
        if event.time_ms <= candles[0].end_ms:
            continue
        while interval < len(rates) and event.time_ms > candles[interval + 1].end_ms:
            interval += 1
        if interval == len(rates):
            break
        rates[interval] += float(event.rate)
    if not all(isfinite(rate) for rate in rates):
        raise ValueError("expected finite aggregate funding rates")
    return tuple(rates)


def run_backtest(
    candles: Sequence[Candle],
    signals: Sequence[float],
    *,
    periods_per_year: float,
    fee_bps: float,
    slippage_bps: float,
    funding_rates: Sequence[float] | None = None,
) -> BacktestResult:
    """Rebalance at each close using its signal, then earn the next interval.

    Targets are signed fractions of pre-trade equity in [-1, 1]. Fees and
    slippage apply to traded notional, including price drift and final exit.
    Positive funding charges longs. None means explicitly unmodelled funding.
    The last signal is validated but cannot initiate a holding interval.
    """
    validate_candles(candles)
    if len(candles) < 2 or len(signals) != len(candles):
        raise ValueError("expected at least 2 candles and exactly one signal per candle")
    if not all(isfinite(signal) and -1 <= signal <= 1 for signal in signals):
        raise ValueError("expected finite signals in [-1, 1]")
    if not isfinite(periods_per_year) or periods_per_year <= 0:
        raise ValueError("expected finite positive periods_per_year")
    if not all(isfinite(cost) and cost >= 0 for cost in (fee_bps, slippage_bps)):
        raise ValueError("expected finite nonnegative fee_bps and slippage_bps")
    cost_rate = (fee_bps + slippage_bps) / 10000
    if cost_rate >= 1:
        raise ValueError("expected combined fees and slippage below 10000 bps")
    rates = tuple(funding_rates) if funding_rates is not None else (0.0,) * (len(candles) - 1)
    if len(rates) != len(candles) - 1 or not all(isfinite(rate) for rate in rates):
        raise ValueError("expected one finite funding rate per holding interval")

    equity = [1.0]
    returns: list[float] = []
    carried_notional = 0.0
    turnover = 0.0
    for i, funding_rate in enumerate(rates):
        capital = equity[-1]
        target_notional = signals[i] * capital
        traded_notional = abs(target_notional - carried_notional)
        if capital - traded_notional * cost_rate <= 0:
            raise ValueError(f"insolvent after rebalancing at holding interval {i}; result rejected")
        turnover += traded_notional / capital
        price_return = float(candles[i + 1].close / candles[i].close) - 1
        next_capital = capital + target_notional * (price_return - funding_rate) - traded_notional * cost_rate
        carried_notional = target_notional * (1 + price_return)
        if i == len(rates) - 1:
            # Report a fully closed position, including the final executable-side cost.
            turnover += abs(carried_notional) / capital
            next_capital -= abs(carried_notional) * cost_rate
        if not isfinite(next_capital) or next_capital <= 0:
            raise ValueError(f"insolvent or nonfinite equity at holding interval {i}; result rejected")
        returns.append(next_capital / capital - 1)
        equity.append(next_capital)

    peak = 1.0
    drawdown = 0.0
    for capital in equity:
        peak = max(peak, capital)
        drawdown = min(drawdown, capital / peak - 1)
    deviation = stdev(returns) if len(returns) > 1 else 0.0
    sharpe = mean(returns) / deviation * sqrt(periods_per_year) if deviation > 0 else 0.0
    if not isfinite(sharpe) or not isfinite(turnover):
        raise ValueError("expected finite performance metrics")
    return BacktestResult(tuple(equity), tuple(returns), equity[-1] - 1, drawdown, sharpe, turnover)
