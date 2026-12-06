from __future__ import annotations

from dataclasses import replace
from decimal import Decimal

import pytest

from quant.candidates import ALL_CANDIDATES, signals_for
from quant.data import HOUR_MS, Candle, Funding
from quant.experiment import CANDIDATES, candidate_signals

D = Decimal


def candles(closes: list[int]) -> tuple[Candle, ...]:
    return tuple(
        Candle(i * HOUR_MS, (i + 1) * HOUR_MS, D(close), D(close + 1), D(close - 1), D(close), D(1), 1)
        for i, close in enumerate(closes)
    )


def funding(count: int, rate: str = "0.00002") -> tuple[Funding, ...]:
    return tuple(Funding(i * HOUR_MS + 1, D(rate), D(0)) for i in range(count))


def test_rejects_unknown_candidate_with_allowlist() -> None:
    with pytest.raises(ValueError, match="candidate must be one of"):
        signals_for(candles([100] * 200), (), "unknown")


def test_breakout_uses_prior_channel_not_current_high() -> None:
    bars = candles([100] * 24 + [103])
    assert signals_for(bars, (), "breakout_24_12") == (0.0,) * 24 + (1.0,)


@pytest.mark.parametrize("candidate", ALL_CANDIDATES)
def test_candidate_has_causal_prefix(candidate: str) -> None:
    bars = candles([100 + (i * 7) % 31 for i in range(400)])
    assert signals_for(bars, funding(400), candidate)[:250] == signals_for(bars[:250], funding(250), candidate)


@pytest.mark.parametrize("candidate", ALL_CANDIDATES)
def test_flat_prices_and_zero_funding_are_finite_and_flat(candidate: str) -> None:
    assert signals_for(candles([100] * 200), funding(200, "0"), candidate) == (0.0,) * 200


@pytest.mark.parametrize("candidate", CANDIDATES)
def test_original_candidates_are_unchanged(candidate: str) -> None:
    bars = candles([100 + i % 17 for i in range(200)])
    assert signals_for(bars, (), candidate) == candidate_signals(bars, candidate)


@pytest.mark.parametrize("close", [D(0), D(-1), D("NaN"), D("Infinity")])
def test_rejects_invalid_close(close: Decimal) -> None:
    bars = candles([100] * 25)
    with pytest.raises(ValueError, match="finite and positive"):
        signals_for((replace(bars[0], close=close),) + bars[1:], (), "momentum_24_1pct")


def test_breakout_uses_prior_channel_not_current_low() -> None:
    assert signals_for(candles([100] * 24 + [97]), (), "breakout_24_12")[-1] == -1.0


@pytest.mark.parametrize(("entry", "exit_price", "direction"), [(103, 101, 1.0), (97, 99, -1.0)])
def test_breakout_exits_at_shorter_opposite_channel(entry: int, exit_price: int, direction: float) -> None:
    result = signals_for(candles([100] * 24 + [entry] * 12 + [exit_price]), (), "breakout_24_12")
    assert result[-2:] == (direction, 0.0)


def test_filter_uses_first_complete_96_bar_window() -> None:
    assert signals_for(candles([100] * 72 + [104] * 24), (), "trend_filter_24_96")[-1] == 1.0


def test_filter_is_flat_inside_deadband() -> None:
    assert signals_for(candles([1000] * 73 + [1001] * 24), (), "trend_filter_24_96")[-1] == 0.0


@pytest.mark.parametrize(("last", "signal"), [(103, 1.0), (97, -1.0), (101, 0.0)])
def test_momentum_threshold_is_strict(last: int, signal: float) -> None:
    assert signals_for(candles([100] * 24 + [last]), (), "momentum_24_1pct")[-1] == signal


@pytest.mark.parametrize(("extreme", "direction"), [(120, -1.0), (80, 1.0)])
def test_zscore_enters_beyond_two_deviations_then_exits_mean(extreme: int, direction: float) -> None:
    assert signals_for(candles([100] * 47 + [extreme, 100]), (), "zscore_48_2")[-2:] == (direction, 0.0)


@pytest.mark.parametrize(("rate", "signal"), [("0.00002", -1.0), ("-0.00002", 1.0), ("0.00001", 0.0)])
def test_carry_requires_24_observed_rates_and_strict_threshold(rate: str, signal: float) -> None:
    assert signals_for(candles([100] * 24), funding(24, rate), "funding_carry_24") == (0.0,) * 23 + (signal,)


def test_future_funding_cannot_change_past_signal() -> None:
    rates = funding(60)
    altered = rates[:24] + tuple(replace(event, rate=D("-0.01")) for event in rates[24:])
    bars = candles([100] * 60)
    assert signals_for(bars, altered, "funding_carry_24")[:24] == signals_for(bars, rates, "funding_carry_24")[:24]


def test_funding_at_close_boundary_is_excluded() -> None:
    rates = tuple(replace(event, time_ms=(i + 1) * HOUR_MS) for i, event in enumerate(funding(24)))
    assert signals_for(candles([100] * 24), rates, "funding_carry_24")[-1] == 0.0


def test_carry_does_not_extend_stale_rates() -> None:
    assert signals_for(candles([100] * 25), funding(24), "funding_carry_24")[-1] == 0.0


def test_carry_rolls_out_old_rates() -> None:
    rates = funding(48)
    rates = rates[:24] + tuple(replace(event, rate=D("-0.00002")) for event in rates[24:])
    assert signals_for(candles([100] * 48), rates, "funding_carry_24")[-1] == 1.0


@pytest.mark.parametrize("rates", [funding(24)[::-1], funding(24)[::2], funding(24) + funding(1)])
def test_carry_rejects_unordered_duplicate_or_gapped_funding(rates: tuple[Funding, ...]) -> None:
    with pytest.raises(ValueError, match="consecutive hour"):
        signals_for(candles([100] * 24), rates, "funding_carry_24")


def test_carry_rejects_nonfinite_rates() -> None:
    with pytest.raises(ValueError, match="rates must be finite"):
        signals_for(candles([100] * 24), funding(24, "NaN"), "funding_carry_24")
