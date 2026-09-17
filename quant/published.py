"""Source-backed fixed signal rules; adaptations are declared, never optimized."""

from __future__ import annotations

from collections.abc import Sequence
from dataclasses import replace
from decimal import Decimal

from quant.data import HOUR_MS, Candle, Dataset, validate_dataset

D = Decimal

HOURLY_CANDIDATES = ("connors_r2_hourly", "alvarez_rsi5_hourly", "bollinger_squeeze_hourly")
SOURCES = {
    "connors_r2_hourly": "https://tradingmarkets.com/recent/the_improved_r2_strategy_84_correct_with_just_6_rules_-674361",
    "alvarez_rsi5_hourly": "https://alvarezquanttrading.com/wp-content/uploads/ftp/5StockMarketSecrets.pdf",
    "bollinger_squeeze_hourly": "https://www.bollingerbands.com/_files/ugd/58be43_f5e967053af44fa083340cacfc5e6226.pdf",
    "btc_session_reversal": "https://www.mdpi.com/1911-8074/19/9/692",
    "eth_session_reversal": "https://www.mdpi.com/1911-8074/19/9/692",
    "reversal_15m": "https://arxiv.org/html/2608.21888v1",
}


def wilder_rsi(prices: Sequence[Decimal], period: int) -> tuple[Decimal | None, ...]:
    if type(period) is not int or period < 1:
        raise ValueError("RSI period must be a positive integer")
    if any(not price.is_finite() or price <= 0 for price in prices):
        raise ValueError("RSI requires finite positive prices")
    values: list[Decimal | None] = [None] * min(len(prices), period)
    gain, loss = D(0), D(0)
    for index in range(1, len(prices)):
        change = prices[index] - prices[index - 1]
        up, down = max(D(0), change), max(D(0), -change)
        if index <= period:
            gain += up / period
            loss += down / period
            if index < period:
                continue
        else:
            gain = (gain * (period - 1) + up) / period
            loss = (loss * (period - 1) + down) / period
        value = D(50) if gain == loss == 0 else D(100) if loss == 0 else 100 - 100 / (1 + gain / loss)
        values.append(value)
    return tuple(values)


def signals_for(dataset: Dataset, candidate: str) -> tuple[float, ...]:
    """Completed-bar targets for next-open execution, not funded recommendations."""
    if candidate not in SOURCES:
        raise ValueError(f"candidate must be one of {', '.join(SOURCES)}")
    validate_dataset(dataset)
    interval = "15m" if candidate == "reversal_15m" else "1h"
    if dataset.interval != interval:
        raise ValueError(f"{candidate} requires {interval} candles")
    if candidate in ("btc_session_reversal", "eth_session_reversal"):
        expected = "BTC" if candidate == "btc_session_reversal" else "ETH"
        if dataset.coin != expected:
            raise ValueError(f"{candidate} requires {expected}; other markets were not declared")
        return _sessions(dataset, eth=expected == "ETH")
    if candidate == "reversal_15m":
        return tuple(-1.0 if bar.close > bar.open else 1.0 if bar.close < bar.open else 0.0 for bar in dataset.candles)
    closes = tuple(bar.close for bar in dataset.candles)
    if candidate == "bollinger_squeeze_hourly":
        return _squeeze(closes)
    rsi = wilder_rsi(closes, 2 if candidate == "connors_r2_hourly" else 5)
    targets: list[float] = []
    position = 0.0
    for index, close in enumerate(closes):
        current = rsi[index]
        if index < 199 or current is None:
            targets.append(0.0)
            continue
        if position:
            if current > (75 if candidate == "connors_r2_hourly" else 65):
                position = 0.0
        elif close > sum(closes[index - 199 : index + 1], D(0)) / 200:
            if candidate == "alvarez_rsi5_hourly":
                entry = current < 20
            else:
                first, second = rsi[index - 2], rsi[index - 1]
                entry = first is not None and second is not None and first < 65 and current < second < first
            if entry:
                position = 1.0
        targets.append(position)
    return tuple(targets)


def aggregate_fifteen_minutes(dataset: Dataset) -> Dataset:
    validate_dataset(dataset)
    if dataset.interval != "5m":
        raise ValueError("15-minute aggregation requires a validated 5m dataset")
    candles: list[Candle] = []
    for index in range(0, len(dataset.candles), 3):
        part = dataset.candles[index : index + 3]
        candles.append(
            Candle(
                part[0].start_ms,
                part[-1].end_ms,
                part[0].open,
                max(bar.high for bar in part),
                min(bar.low for bar in part),
                part[-1].close,
                sum((bar.volume for bar in part), D(0)),
                sum(bar.trades for bar in part),
            )
        )
    aggregated = replace(dataset, interval="15m", candles=tuple(candles))
    validate_dataset(aggregated)
    return aggregated


def _sessions(dataset: Dataset, *, eth: bool) -> tuple[float, ...]:
    """End timestamps label observed closes; same-session lag is exactly 24 hours."""
    daytime = 5 if eth else 8
    observed: dict[int, Decimal] = {}
    targets: list[float] = []
    for bar in dataset.candles:
        observed[bar.end_ms] = bar.close
        session_start = bar.end_ms - (bar.end_ms - daytime * HOUR_MS) % (12 * HOUR_MS)
        is_day = session_start // HOUR_MS % 24 == daytime
        if eth and not is_day:
            target = 1.0
        else:
            previous_start = session_start - 24 * HOUR_MS
            previous_end = previous_start + 12 * HOUR_MS
            start_price, end_price = observed.get(previous_start), observed.get(previous_end)
            if start_price is None or end_price is None or start_price == end_price:
                target = 0.0
            else:
                target = -1.0 if end_price > start_price else 1.0
        targets.append(target)
    return tuple(targets)


def _squeeze(prices: Sequence[Decimal]) -> tuple[float, ...]:
    widths: list[Decimal] = []
    squeeze_indices: list[int] = []
    targets: list[float] = []
    position = 0.0
    for index, price in enumerate(prices):
        if index < 19:
            targets.append(0.0)
            continue
        window = prices[index - 19 : index + 1]
        middle = sum(window, D(0)) / 20
        std = (sum(((value - middle) ** 2 for value in window), D(0)) / 20).sqrt()
        upper, lower = middle + 2 * std, middle - 2 * std
        width = (upper - lower) / middle
        widths.append(width)
        prior_squeeze = any(index - 5 <= previous < index for previous in squeeze_indices[-5:])
        if len(widths) >= 125 and width == min(widths[-125:]):
            squeeze_indices.append(index)
        if position > 0 and price < middle or position < 0 and price > middle:
            position = 0.0
        elif not position and prior_squeeze:
            position = 1.0 if price > upper else -1.0 if price < lower else 0.0
        targets.append(position)
    return tuple(targets)
