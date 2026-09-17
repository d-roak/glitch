from __future__ import annotations

from dataclasses import replace
from decimal import Decimal

import pytest

from quant.data import HOUR_MS, Candle, Dataset, Funding
from quant.paper import simulate
from quant.published import SOURCES, aggregate_fifteen_minutes, signals_for, wilder_rsi

D = Decimal


def dataset(prices: list[Decimal] | None = None, *, coin: str = "BTC", step: int = HOUR_MS) -> Dataset:
    closes = prices if prices is not None else [D(100 + (index * 7) % 31) for index in range(600)]
    candles = tuple(
        Candle(i * step, (i + 1) * step, price, price, price, price, D(1), 1) for i, price in enumerate(closes)
    )
    end = len(closes) * step
    funding = tuple(Funding(time, D(0), D(0)) for time in range(0, end, HOUR_MS))
    return Dataset("mainnet", coin, "1h" if step == HOUR_MS else "5m", 0, end, end + HOUR_MS, candles, funding)


def test_rsi_uses_wilder_seed_and_recursive_average() -> None:
    values = wilder_rsi([D(10), D(12), D(11), D(13)], 2)
    assert values[:2] == (None, None)
    assert values[2] == D(100) - D(100) / 3
    assert values[3] == D(100) - D(100) / 7


@pytest.mark.parametrize("prices,expected", [([1, 2, 3], 100), ([3, 2, 1], 0), ([2, 2, 2], 50)])
def test_rsi_defines_zero_gain_and_loss_edges(prices: list[int], expected: int) -> None:
    assert wilder_rsi(list(map(D, prices)), 2)[-1] == expected


def test_rsi_rejects_invalid_period_and_nonpositive_price() -> None:
    with pytest.raises(ValueError, match="period"):
        wilder_rsi([D(1)], 0)
    with pytest.raises(ValueError, match="positive"):
        wilder_rsi([D(0)], 2)


def test_unknown_strategy_is_rejected() -> None:
    with pytest.raises(ValueError, match="candidate"):
        signals_for(dataset(), "magic")


def test_session_strategy_rejects_wrong_market() -> None:
    with pytest.raises(ValueError, match="BTC"):
        signals_for(dataset(coin="ETH"), "btc_session_reversal")


def test_fifteen_minute_aggregation_preserves_ohlcv_and_funding() -> None:
    original = dataset([D(i + 100) for i in range(24)], step=300000)
    aggregated = aggregate_fifteen_minutes(original)
    assert aggregated.interval == "15m"
    assert aggregated.candles[0] == Candle(0, 900000, D(100), D(102), D(100), D(102), D(3), 3)
    assert aggregated.funding == original.funding


def test_fifteen_minute_aggregation_rejects_other_intervals() -> None:
    with pytest.raises(ValueError, match="5m"):
        aggregate_fifteen_minutes(dataset())


@pytest.mark.parametrize("candidate", SOURCES)
def test_every_published_rule_is_prefix_causal(candidate: str) -> None:
    original = dataset(coin="ETH" if candidate == "eth_session_reversal" else "BTC")
    if candidate == "reversal_15m":
        original = aggregate_fifteen_minutes(dataset(step=300000))
    cutoff = len(original.candles) // 2
    end = original.candles[cutoff - 1].end_ms
    prefix = replace(
        original,
        end_ms=end,
        candles=original.candles[:cutoff],
        funding=tuple(event for event in original.funding if event.time_ms < end),
    )
    assert signals_for(original, candidate)[:cutoff] == signals_for(prefix, candidate)


def test_connors_r2_requires_three_falling_readings_and_exits_on_strength() -> None:
    prices = [D(100)] * 195 + [D(150)] * 5 + [D(149), D(148), D(147), D(160)]
    targets = signals_for(dataset(prices), "connors_r2_hourly")
    assert targets[:202] == (0.0,) * 202
    assert targets[202:] == (1.0, 0.0)


def test_alvarez_rsi5_uses_published_20_and_65_thresholds() -> None:
    prices = [D(100)] * 195 + [D(150)] * 5 + list(map(D, range(149, 129, -1))) + [D(160)]
    targets = signals_for(dataset(prices), "alvarez_rsi5_hourly")
    assert targets[:212] == (0.0,) * 212
    assert targets[212:-1] == (1.0,) * 8
    assert targets[-1] == 0


@pytest.mark.parametrize("candidate", ["connors_r2_hourly", "alvarez_rsi5_hourly"])
def test_rsi_rules_do_not_buy_weakness_below_the_trend_filter(candidate: str) -> None:
    prices = [D(300 - i) for i in range(250)]
    assert set(signals_for(dataset(prices), candidate)) == {0.0}


@pytest.mark.parametrize("direction", [1, -1])
def test_bollinger_breakout_waits_for_squeeze_and_exits_at_middle(direction: int) -> None:
    prices = [D(100)] * 144 + [D(100 + 10 * direction), D(100 - direction)]
    targets = signals_for(dataset(prices), "bollinger_squeeze_hourly")
    assert targets[:144] == (0.0,) * 144
    assert targets[144:] == (float(direction), 0.0)


def test_bollinger_cannot_trade_before_full_width_warmup() -> None:
    prices = [D(100)] * 140 + [D(110)]
    assert set(signals_for(dataset(prices), "bollinger_squeeze_hourly")) == {0.0}


@pytest.mark.parametrize("bars_since_squeeze,expected", [(5, 1.0), (6, 0.0)])
def test_bollinger_squeeze_expires_after_five_completed_bars(bars_since_squeeze: int, expected: float) -> None:
    # The initial breakout and middle-band exit leave the strategy flat without
    # another squeeze: the preceding zero-width minimum remains in its window.
    prices = [D(100)] * 144 + [D(110), D(99)] + [D(100)] * (bars_since_squeeze - 3) + [D(120)]
    assert signals_for(dataset(prices), "bollinger_squeeze_hourly")[-1] == expected


def test_btc_session_uses_previous_day_same_session_not_previous_half_day() -> None:
    prices = [D(100)] * 72
    prices[7] = D(100)  # Day-0 08:00 boundary close.
    prices[19] = D(120)  # Day-0 day increased, so Day-1 day must short.
    prices[31] = D(90)  # Intervening night decreased, which must not set day signal.
    targets = signals_for(dataset(prices), "btc_session_reversal")
    assert targets[31:43] == (-1.0,) * 12
    assert targets[43] == 1  # Day-1 night reverses the prior night's decline.


def test_btc_session_targets_fill_at_next_open_on_the_utc_boundary() -> None:
    prices = [D(100)] * 72
    prices[19] = D(120)
    prices[31] = D(90)
    original = dataset(prices)
    result = simulate(
        original.candles,
        original.funding,
        signals_for(original, "btc_session_reversal"),
        sz_decimals=5,
        fee_bps=D(0),
        slippage_bps=D(0),
    )
    # The 08:00 decision sees the preceding close of 90, but executes at the
    # new candle's open of 100. Later changes occur at 20:00 and 08:00 UTC.
    entries = [(trade.timestamp_ms, trade.side, trade.price) for trade in result.trades if not trade.reduce_only]
    assert entries == [(32 * HOUR_MS, "sell", D(100)), (44 * HOUR_MS, "buy", D(100)), (56 * HOUR_MS, "sell", D(100))]


def test_eth_night_is_long_and_day_reverses_previous_day() -> None:
    prices = [D(100)] * 72
    prices[4] = D(100)
    prices[16] = D(120)
    targets = signals_for(dataset(prices, coin="ETH"), "eth_session_reversal")
    assert targets[16:28] == (1.0,) * 12
    assert targets[28:40] == (-1.0,) * 12


def test_session_missing_or_zero_lag_stays_flat() -> None:
    targets = signals_for(dataset([D(100)] * 72), "btc_session_reversal")
    assert set(targets) == {0.0}


def test_one_lag_reversal_uses_intrabar_return_and_ties_are_flat() -> None:
    original = aggregate_fifteen_minutes(dataset([D(100)] * 24, step=300000))
    bars = (
        replace(original.candles[0], open=D(90), low=D(90)),
        replace(original.candles[1], open=D(110), high=D(110)),
        *original.candles[2:],
    )
    assert signals_for(replace(original, candles=bars), "reversal_15m")[:3] == (-1.0, 1.0, 0.0)


@pytest.mark.parametrize("candidate", SOURCES)
def test_published_rules_reject_wrong_interval(candidate: str) -> None:
    with pytest.raises(ValueError, match="requires"):
        signals_for(dataset(step=300000), candidate)


def test_aggregation_never_fills_missing_candles() -> None:
    original = dataset([D(100)] * 24, step=300000)
    with pytest.raises(ValueError, match="coverage"):
        aggregate_fifteen_minutes(replace(original, candles=original.candles[1:]))
