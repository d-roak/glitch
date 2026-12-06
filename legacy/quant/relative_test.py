from __future__ import annotations

import math
from dataclasses import replace
from decimal import Decimal

import pytest

from quant.data import HOUR_MS, Candle, Dataset, Funding
from quant.relative import PairModel, evaluate_pair, fit_pair, simulate_pair

D = Decimal
STEP = 300_000


def training_bars(count: int = 480) -> tuple[tuple[Candle, ...], tuple[Candle, ...]]:
    left: list[Candle] = []
    right: list[Candle] = []
    for index in range(count):
        x = 4 + index * 0.0003
        residual = 0.008 * math.sin(index * 0.5)
        prices = D(str(math.exp(0.4 + 0.8 * x + residual))), D(str(math.exp(x)))
        for bars, price in zip((left, right), prices, strict=True):
            bars.append(Candle(index * STEP, (index + 1) * STEP, price, price, price, price, D(100), 10))
    return tuple(left), tuple(right)


def test_pair_fit_rejects_misaligned_training() -> None:
    left, right = training_bars()
    with pytest.raises(ValueError, match="aligned"):
        fit_pair(left, right[1:])


def test_pair_fit_rejects_constant_regressor() -> None:
    left, right = training_bars()
    right = tuple(replace(bar, open=D(100), high=D(100), low=D(100), close=D(100)) for bar in right)
    with pytest.raises(ValueError, match="variance"):
        fit_pair(left, right)


def test_training_estimates_fixed_relationship() -> None:
    left, right = training_bars()
    assert fit_pair(left, right).beta == pytest.approx(0.8, abs=0.005)


MODEL = PairModel(0, 1, 0, 0.01, 0.8, -math.log(2) / math.log(0.8))


def pair_data(zscores: list[float] | None = None, *, hours: int = 2) -> tuple[Dataset, Dataset]:
    zs = zscores if zscores is not None else [-2.5] * (hours * 12)
    left: list[Candle] = []
    right: list[Candle] = []
    for index, zscore in enumerate(zs):
        left_price, right_price = D(str(100 * math.exp(zscore * 0.01))), D(100)
        for bars, price in zip((left, right), (left_price, right_price), strict=True):
            bars.append(Candle(index * STEP, (index + 1) * STEP, price, price, price, price, D(100), 10))
    events = tuple(Funding(i * HOUR_MS, D(0), D(0)) for i in range(hours))
    args = ("mainnet", "BTC", "5m", 0, hours * HOUR_MS, 1000 * HOUR_MS, tuple(left), events)
    first = Dataset(*args)
    return first, replace(first, coin="ETH", candles=tuple(right))


def test_pair_engine_rejects_mismatched_symbols() -> None:
    left, right = pair_data()
    with pytest.raises(ValueError, match="distinct"):
        simulate_pair(
            left, replace(right, coin=left.coin), MODEL, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5")
        )


def test_pair_entries_are_next_open_and_charge_all_four_fills() -> None:
    left, right = pair_data([-2.5, -2.5, 0] + [0] * 21)
    result = simulate_pair(left, right, MODEL, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5"))
    assert len(result.fills) == 4
    assert [fill.timestamp_ms for fill in result.fills] == [STEP, STEP, 3 * STEP, 3 * STEP]
    assert result.fills[0].signed_quantity > 0 > result.fills[1].signed_quantity
    assert all(fill.fee == abs(fill.signed_quantity) * fill.price * D("0.00045") for fill in result.fills)
    assert sum(trade.net_pnl_usdc for trade in result.round_trips) == pytest.approx(result.equity[-1] - 100)


def test_expensive_pair_never_enters() -> None:
    left, right = pair_data()
    result = simulate_pair(left, right, MODEL, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D(60))
    assert not result.fills


def test_pair_never_enters_one_leg_below_minimum() -> None:
    left, right = pair_data()
    result = simulate_pair(left, right, MODEL, left_sz_decimals=0, right_sz_decimals=0, fee_bps=D("4.5"))
    assert not result.fills
    assert result.skipped_entries > 0


def test_delayed_entry_adds_one_bar_without_changing_the_signal_timestamp() -> None:
    left, right = pair_data([-2.5] * 4 + [0] * 20)
    result = simulate_pair(left, right, MODEL, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5"), delay_bars=2)
    assert [fill.timestamp_ms for fill in result.fills] == [2 * STEP, 2 * STEP, 6 * STEP, 6 * STEP]


def test_pair_maximum_holding_time_is_sixty_minutes() -> None:
    left, right = pair_data()
    result = simulate_pair(left, right, MODEL, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5"))
    trade = result.round_trips[0]
    assert (trade.exit_ms - trade.entry_ms, trade.exit_reason) == (HOUR_MS, "time_limit")


def test_breakdown_stops_new_entries_for_the_segment() -> None:
    left, right = pair_data([-2.5] * 3 + [-4.5] + [-2.5] * 20)
    result = simulate_pair(left, right, MODEL, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5"))
    assert len(result.round_trips) == 1
    assert result.round_trips[0].exit_reason == "relationship_break"


def test_breakdown_while_flat_prevents_a_later_entry() -> None:
    left, right = pair_data([-4.5] + [-2.5] * 23)
    result = simulate_pair(left, right, MODEL, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5"))
    assert not result.fills


def test_breakdown_cancels_a_pending_delayed_entry() -> None:
    left, right = pair_data([-2.5, -4.5] + [-2.5] * 22)
    result = simulate_pair(left, right, MODEL, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5"), delay_bars=2)
    assert not result.fills


def test_terminal_close_uses_a_covered_open_not_the_uncovered_funding_boundary() -> None:
    left, right = pair_data()
    result = simulate_pair(
        left, right, MODEL, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5"), control="long"
    )
    assert result.round_trips[-1].exit_ms == left.candles[-1].start_ms


def test_funding_at_exit_belongs_to_the_old_pair_and_reconciles() -> None:
    left, right = pair_data([-2.5] * 11 + [0] * 13)
    left = replace(left, funding=tuple(replace(event, rate=D("0.001")) for event in left.funding))
    right = replace(right, funding=tuple(replace(event, rate=D("-0.002")) for event in right.funding))
    result = simulate_pair(left, right, MODEL, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5"))
    a, b = result.fills[:2]
    expected = a.signed_quantity * left.candles[12].open * D("0.001")
    expected += b.signed_quantity * right.candles[12].open * D("-0.002")
    assert result.funding_paid == expected > 0
    assert result.round_trips[0].funding_paid_usdc == expected
    assert result.round_trips[0].exit_ms == HOUR_MS


def test_funding_at_entry_does_not_charge_the_new_pair() -> None:
    left, right = pair_data([0] * 11 + [-2.5] * 2 + [0] * 11)
    left = replace(left, funding=tuple(replace(event, rate=D("0.01")) for event in left.funding))
    result = simulate_pair(left, right, MODEL, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5"))
    assert result.fills[0].timestamp_ms == HOUR_MS
    assert result.funding_paid == 0


def test_hedge_rounding_cannot_silently_create_large_directional_exposure() -> None:
    left, right = pair_data()
    # A whole-unit lot at a 20 USDC price leaves a >5% hedge error against 25 USDC.
    model = replace(MODEL, intercept=-math.log(5))
    left = replace(
        left,
        candles=tuple(
            replace(bar, open=bar.open / 5, high=bar.high / 5, low=bar.low / 5, close=bar.close / 5)
            for bar in left.candles
        ),
    )
    result = simulate_pair(left, right, model, left_sz_decimals=0, right_sz_decimals=3, fee_bps=D("4.5"))
    assert not result.fills


@pytest.mark.parametrize("cost", [D("NaN"), D(-1), D(10000)])
def test_pair_costs_reject_nonfinite_negative_and_extreme_values(cost: Decimal) -> None:
    left, right = pair_data()
    with pytest.raises(ValueError, match="costs"):
        simulate_pair(left, right, MODEL, left_sz_decimals=3, right_sz_decimals=3, fee_bps=cost)


def research_data() -> tuple[Dataset, Dataset]:
    left, right = training_bars(1440)
    funding = tuple(Funding(index * HOUR_MS, D(0), D(0)) for index in range(120))
    first = Dataset("mainnet", "BTC", "5m", 0, 120 * HOUR_MS, 121 * HOUR_MS, left, funding)
    return first, replace(first, coin="ETH", candles=right)


def test_holdout_changes_cannot_change_fit_or_validation() -> None:
    left, right = research_data()
    original = evaluate_pair(left, right, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5"))
    assert original["model"] is not None
    changed = replace(
        left,
        candles=left.candles[:1152]
        + tuple(
            replace(bar, open=bar.open * 2, high=bar.high * 2, low=bar.low * 2, close=bar.close * 2)
            for bar in left.candles[1152:]
        ),
    )
    amended = evaluate_pair(changed, right, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5"))
    assert original["model"] == amended["model"]
    assert original["validation"] == amended["validation"]
    assert original["live_eligible"] is False


def test_bad_training_relationship_is_reported_without_forcing_trades() -> None:
    left, right = research_data()
    right = replace(
        right, candles=tuple(replace(bar, open=D(100), high=D(100), low=D(100), close=D(100)) for bar in right.candles)
    )
    result = evaluate_pair(left, right, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5"))
    assert result["decision"] == "model_rejected"
    assert result["holdout"] is None
    assert result["model_rejections"]


@pytest.mark.parametrize("zscore", [-2.5, 2.5])
@pytest.mark.parametrize("slippage", [D(0), D(2), D(10)])
def test_both_pair_directions_reconcile_independent_leg_pnl(zscore: float, slippage: Decimal) -> None:
    left, right = pair_data([zscore] * 2 + [0] * 22)
    result = simulate_pair(
        left, right, MODEL, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5"), slippage_bps=slippage
    )
    a, b, exit_a, exit_b = result.fills
    gross = a.signed_quantity * (exit_a.price - a.price) + b.signed_quantity * (exit_b.price - b.price)
    fees = sum(fill.fee for fill in result.fills)
    assert abs(result.equity[-1] - (100 + gross - fees)) < D("1e-18")
    assert abs(a.signed_quantity) * a.price + abs(b.signed_quantity) * b.price + a.fee + b.fee <= 50
    assert exit_a.signed_quantity == -a.signed_quantity and exit_b.signed_quantity == -b.signed_quantity


def test_funding_after_entry_boundary_is_charged_and_credit_stress_discards_receipts() -> None:
    left, right = pair_data([0] * 11 + [-2.5] * 2 + [0] * 11)
    left = replace(
        left, funding=tuple(replace(event, time_ms=event.time_ms + 100, rate=D("-0.001")) for event in left.funding)
    )
    credited = simulate_pair(left, right, MODEL, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5"))
    stressed = simulate_pair(
        left, right, MODEL, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5"), credit_funding=False
    )
    assert credited.funding_paid < 0
    assert stressed.funding_paid == 0
    assert abs(credited.equity[-1] - stressed.equity[-1] + credited.funding_paid) < D("1e-18")


@pytest.mark.parametrize("precision", [-1, 7, True])
def test_pair_engine_rejects_unsupported_size_precision(precision: int) -> None:
    left, right = pair_data()
    with pytest.raises(ValueError, match="precision"):
        simulate_pair(left, right, MODEL, left_sz_decimals=precision, right_sz_decimals=3, fee_bps=D("4.5"))


@pytest.mark.parametrize("delay", [0, 3, True])
def test_pair_engine_rejects_unsupported_delays(delay: int) -> None:
    left, right = pair_data()
    with pytest.raises(ValueError, match="delay_bars"):
        simulate_pair(left, right, MODEL, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5"), delay_bars=delay)


@pytest.mark.parametrize("coefficient", [float("nan"), float("inf"), -1, 0, 5])
def test_pair_engine_rejects_invalid_models(coefficient: float) -> None:
    left, right = pair_data()
    with pytest.raises(ValueError, match="finite|beta"):
        simulate_pair(
            left, right, replace(MODEL, beta=coefficient), left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5")
        )


@pytest.mark.parametrize("half_life", [0.5, 13])
def test_pair_engine_rejects_wrong_horizon(half_life: float) -> None:
    left, right = pair_data()
    with pytest.raises(ValueError, match="half-life"):
        simulate_pair(
            left,
            right,
            replace(MODEL, half_life_bars=half_life),
            left_sz_decimals=3,
            right_sz_decimals=3,
            fee_bps=D("4.5"),
        )


def test_pair_engine_rejects_nonexecuting_candles() -> None:
    left, right = pair_data()
    left = replace(left, candles=(replace(left.candles[0], volume=D(0)), *left.candles[1:]))
    with pytest.raises(ValueError, match="Zero-volume"):
        simulate_pair(left, right, MODEL, left_sz_decimals=3, right_sz_decimals=3, fee_bps=D("4.5"))


def test_training_rejects_nonpositive_prices() -> None:
    left, right = training_bars()
    with pytest.raises(ValueError, match="positive"):
        fit_pair((replace(left[0], close=D(0)), *left[1:]), right)


@pytest.mark.parametrize("fee", [D(0), D("NaN"), D(4999)])
def test_evaluation_rejects_fee_understatement_and_invalid_stress_costs(fee: Decimal) -> None:
    left, right = research_data()
    with pytest.raises(ValueError, match="fee budget"):
        evaluate_pair(left, right, left_sz_decimals=3, right_sz_decimals=3, fee_bps=fee)


def test_rwa_evaluation_cannot_assume_native_fees() -> None:
    left, right = research_data()
    with pytest.raises(ValueError, match="fee budget"):
        evaluate_pair(
            replace(left, coin="xyz:GOLD"),
            replace(right, coin="xyz:SILVER"),
            left_sz_decimals=3,
            right_sz_decimals=3,
            fee_bps=D("4.5"),
        )
