from __future__ import annotations

from dataclasses import replace
from decimal import Decimal

import pytest

from quant.data import Candle, Funding
from quant.paper import Bracket, PaperResult, PaperTrade, simulate

D = Decimal
HOUR = 3600000


def test_terminal_exit_uses_last_covered_open_not_uncovered_end() -> None:
    candles = list(bars(["100", "100", "110"]))
    candles[-1] = replace(candles[-1], close=D(150), high=D(150))
    result = simulate(candles, funding(3), [1, 1, 1], sz_decimals=3, fee_bps=D(0), slippage_bps=D(0))
    assert (result.trades[-1].timestamp_ms, result.trades[-1].price) == (2 * HOUR, D(110))


@pytest.mark.parametrize("direction", [-1, 1])
def test_terminal_open_settlement_precedes_liquidation_and_later_funding_is_flat(direction: int) -> None:
    candles = bars(["100", "100", "100"])
    events = (Funding(10, D(0), D(0)), Funding(HOUR + 10, D(".01"), D(0)), Funding(2 * HOUR, D(".02"), D(0)))
    result = simulate(candles, events, [direction] * 3, sz_decimals=3, fee_bps=D(0), slippage_bps=D(0))
    assert result.funding_paid == D(direction) * D(".75")


def test_terminal_intrabar_funding_does_not_charge_closed_position() -> None:
    result = simulate(
        bars(["100", "100", "100"]), funding(3, ".01"), [1, 1, 1], sz_decimals=3, fee_bps=D(0), slippage_bps=D(0)
    )
    assert result.funding_paid == D(".25")


@pytest.mark.parametrize("signals", [[0, 1, 1], [0, -1, -1]])
def test_terminal_open_never_enters_a_new_position(signals: list[float]) -> None:
    result = simulate(bars(["100", "100", "100"]), funding(3), signals, sz_decimals=3, fee_bps=D(9), slippage_bps=D(2))
    assert (result.trades, result.skipped_entries, result.equity[-1]) == ((), 0, D(100))


def test_two_candles_have_no_tradable_open_before_terminal_exit() -> None:
    result = simulate(bars(["100", "100"]), funding(2), [1, 1], sz_decimals=3, fee_bps=D(9), slippage_bps=D(2))
    assert result.trades == ()


@pytest.mark.parametrize("direction", [-1, 1])
def test_terminal_signal_flip_only_closes_the_existing_position(direction: int) -> None:
    result = simulate(
        bars(["100", "100", "100"]),
        funding(3),
        [direction, -direction, 0],
        sz_decimals=3,
        fee_bps=D(0),
        slippage_bps=D(0),
    )
    assert [(trade.timestamp_ms, trade.reduce_only) for trade in result.trades] == [(HOUR, False), (2 * HOUR, True)]


def test_five_minute_segment_exits_before_uncovered_hourly_settlement() -> None:
    interval = HOUR // 12
    candles = tuple(
        Candle(i * interval, (i + 1) * interval, D(100), D(100), D(100), D(100), D(1), 1) for i in range(12)
    )
    result = simulate(candles, (Funding(0, D(".01"), D(0)),), [1] * 12, sz_decimals=3, fee_bps=D(0), slippage_bps=D(0))
    assert result.trades[-1].timestamp_ms == HOUR - interval


@pytest.mark.parametrize("direction, expected", [(-1, D(0)), (1, D(".25"))])
def test_funding_stress_discards_receipts_but_keeps_payments(direction: int, expected: Decimal) -> None:
    result = simulate(
        bars(["100", "100", "100"]),
        funding(3, ".01"),
        [direction, direction, 0],
        sz_decimals=3,
        fee_bps=D(0),
        slippage_bps=D(0),
        credit_funding=False,
    )
    assert result.funding_paid == expected


def test_rejects_non_boolean_funding_credit_policy() -> None:
    with pytest.raises(ValueError, match="boolean"):
        simulate(
            bars(["100", "100"]),
            funding(2),
            [0, 0],
            sz_decimals=3,
            fee_bps=D(0),
            slippage_bps=D(0),
            credit_funding=1,  # type: ignore[arg-type]
        )


def bars(prices: list[str]) -> tuple[Candle, ...]:
    return tuple(Candle(i * HOUR, (i + 1) * HOUR, D(p), D(p), D(p), D(p), D(1), 1) for i, p in enumerate(prices))


def funding(count: int, rate: str = "0") -> tuple[Funding, ...]:
    return tuple(Funding(i * HOUR + 10, D(rate), D(0)) for i in range(count))


def test_signal_trades_next_open_and_never_earns_prior_jump() -> None:
    result = simulate(
        bars(["100", "200", "200"]), funding(3), [1, 1, 0], sz_decimals=3, fee_bps=D(0), slippage_bps=D(0)
    )
    assert [(trade.timestamp_ms, trade.price) for trade in result.trades] == [(HOUR, D(200)), (2 * HOUR, D(200))]
    assert result.total_return == 0


def test_short_cover_is_reduce_only_and_realizes_gain() -> None:
    result = simulate(
        bars(["100", "100", "50"]), funding(3), [-1, 0, 0], sz_decimals=3, fee_bps=D(0), slippage_bps=D(0)
    )
    assert [(t.side, t.quantity, t.reduce_only) for t in result.trades] == [
        ("sell", D(".25"), False),
        ("buy", D(".25"), True),
    ]
    assert result.equity[-1] == D("112.50")


def test_fee_and_adverse_slippage_apply_both_sides() -> None:
    result = simulate(
        bars(["100", "100", "100"]), funding(3), [1, 0, 0], sz_decimals=3, fee_bps=D(100), slippage_bps=D(100)
    )
    assert [(t.quantity, t.price, t.fee) for t in result.trades] == [
        (D(".245"), D(101), D(".24745")),
        (D(".245"), D(99), D(".24255")),
    ]
    assert result.equity[-1] == D("99.02")


def test_positive_funding_charges_longs_at_containing_open() -> None:
    result = simulate(
        bars(["100", "100", "200", "200"]),
        funding(4, ".01"),
        [1, 1, 0, 0],
        sz_decimals=3,
        fee_bps=D(0),
        slippage_bps=D(0),
    )
    assert result.funding_paid == D(".75")


def test_funding_exact_open_precedes_direction_change() -> None:
    events = (Funding(0, D(0), D(0)), Funding(HOUR, D(".01"), D(0)), Funding(2 * HOUR, D(".01"), D(0)))
    result = simulate(bars(["100", "100", "100"]), events, [1, -1, 0], sz_decimals=3, fee_bps=D(0), slippage_bps=D(0))
    assert result.funding_paid == D(".25")


def test_fixed_quantity_does_not_micro_rebalance() -> None:
    result = simulate(
        bars(["100", "100", "101", "102"]), funding(4), [1, 1, 1, 0], sz_decimals=3, fee_bps=D(0), slippage_bps=D(0)
    )
    assert len(result.trades) == 2


def test_below_minimum_entry_is_counted() -> None:
    result = simulate(
        bars(["100", "100", "100"]),
        funding(3),
        [1, 1, 0],
        exposure=D(".05"),
        sz_decimals=3,
        fee_bps=D(0),
        slippage_bps=D(0),
    )
    assert (result.trades, result.skipped_entries) == ((), 1)


def test_skipped_entry_waits_for_new_signal_direction_even_if_price_becomes_affordable() -> None:
    result = simulate(
        bars(["100", "100", "20", "20", "20"]),
        funding(5),
        [1, 1, -1, -1, 0],
        sz_decimals=0,
        fee_bps=D(0),
        slippage_bps=D(0),
    )
    assert result.skipped_entries == 1
    assert result.trades == (
        PaperTrade(3 * HOUR, "sell", D(1), D(20), D(0), False),
        PaperTrade(4 * HOUR, "buy", D(1), D(20), D(0), True),
    )


def test_intrabar_stop_wins_double_touch_after_funding_and_stays_flat() -> None:
    candles = list(bars(["100"] * 5))
    candles[1] = replace(candles[1], high=D(103), low=D(97))
    result = simulate(
        candles,
        funding(5, ".01"),
        [1, 1, -1, 0, 0],
        sz_decimals=2,
        fee_bps=D(0),
        slippage_bps=D(0),
        bracket=Bracket(D(".02"), D(".01")),
    )
    assert result == PaperResult(
        equity=tuple(map(D, ["100", "100", "99.5", "99.5", "99.74", "99.74"])),
        trades=(
            PaperTrade(HOUR, "buy", D(".25"), D(100), D(0), False),
            PaperTrade(2 * HOUR - 1, "sell", D(".25"), D(99), D(0), True),
            PaperTrade(3 * HOUR, "sell", D(".24"), D(100), D(0), False),
            PaperTrade(4 * HOUR, "buy", D(".24"), D(100), D(0), True),
        ),
        total_return=D("-.0026"),
        max_drawdown=D("-.005"),
        funding_paid=D(".01"),
        skipped_entries=0,
    )


@pytest.mark.parametrize(
    ("direction", "opening_mark", "exit_price", "closing_equity"),
    [(1, "95", "95", "98.75"), (1, "105", "102", "100.50"), (-1, "105", "105", "98.75"), (-1, "95", "98", "100.50")],
)
def test_opening_gap_stops_fill_at_open_and_targets_fill_at_trigger(
    direction: int, opening_mark: str, exit_price: str, closing_equity: str
) -> None:
    result = simulate(
        bars(["100", "100", opening_mark, "100"]),
        funding(4, ".01"),
        [direction] * 4,
        sz_decimals=2,
        fee_bps=D(0),
        slippage_bps=D(0),
        bracket=Bracket(D(".02"), D(".01")),
    )
    entry, exit_trade = result.trades
    assert (exit_trade.timestamp_ms, exit_trade.price, exit_trade.reduce_only) == (2 * HOUR, D(exit_price), True)
    assert exit_trade.quantity == entry.quantity == D(".25")
    assert result.funding_paid == D(direction) * D(".25")
    assert result.equity[-1] == D(closing_equity) - result.funding_paid


def test_rejects_combined_costs_at_full_notional() -> None:
    with pytest.raises(ValueError, match="combined fees and slippage"):
        simulate(bars(["100"] * 3), funding(3), [1, 0, 0], sz_decimals=2, fee_bps=D(4000), slippage_bps=D(6000))


def test_quantity_rounds_down_and_exact_minimum_is_accepted() -> None:
    result = simulate(
        bars(["100", "100", "100"]),
        funding(3),
        [1, 0, 0],
        exposure=D(".109"),
        sz_decimals=1,
        fee_bps=D(0),
        slippage_bps=D(0),
    )
    assert result.trades[0].quantity == D(".1")


@pytest.mark.parametrize("exposure", ["0", "-1", "1.1", "NaN"])
def test_rejects_invalid_exposure(exposure: str) -> None:
    with pytest.raises(ValueError, match="exposure"):
        simulate(
            bars(["100", "100"]),
            funding(2),
            [1, 0],
            exposure=D(exposure),
            sz_decimals=3,
            fee_bps=D(0),
            slippage_bps=D(0),
        )


@pytest.mark.parametrize("signals", [[1], [2, 0], [float("nan"), 0]])
def test_rejects_invalid_signals(signals: list[float]) -> None:
    with pytest.raises(ValueError, match="signal"):
        simulate(bars(["100", "100"]), funding(2), signals, sz_decimals=3, fee_bps=D(0), slippage_bps=D(0))


def test_rejects_missing_funding() -> None:
    with pytest.raises(ValueError, match="funding"):
        simulate(bars(["100", "100"]), funding(1), [1, 0], sz_decimals=3, fee_bps=D(0), slippage_bps=D(0))


def test_rejects_intrabar_insolvency_even_if_close_recovers() -> None:
    candles = list(bars(["100", "100", "100"]))
    candles[1] = replace(candles[1], high=D(600))
    with pytest.raises(ValueError, match="insolvent"):
        simulate(candles, funding(3), [-1, -1, 0], sz_decimals=3, fee_bps=D(0), slippage_bps=D(0))


def test_funding_credit_cannot_rescue_prior_intrabar_insolvency() -> None:
    candles = list(bars(["100", "100", "100"]))
    candles[1] = replace(candles[1], high=D(600))
    with pytest.raises(ValueError, match="insolvent"):
        simulate(candles, funding(3, "2"), [-1, -1, 0], sz_decimals=3, fee_bps=D(0), slippage_bps=D(0))


@pytest.mark.parametrize("cost", ["-1", "NaN", "Infinity", "10000"])
def test_rejects_invalid_fee(cost: str) -> None:
    with pytest.raises(ValueError, match="fee_bps"):
        simulate(bars(["100", "100"]), funding(2), [1, 0], sz_decimals=3, fee_bps=D(cost), slippage_bps=D(0))


@pytest.mark.parametrize("cost", ["-1", "NaN", "10000"])
def test_rejects_invalid_slippage(cost: str) -> None:
    with pytest.raises(ValueError, match="slippage_bps"):
        simulate(bars(["100", "100"]), funding(2), [1, 0], sz_decimals=3, fee_bps=D(0), slippage_bps=D(cost))


@pytest.mark.parametrize("precision", [-1, 7, True])
def test_rejects_invalid_precision(precision: int) -> None:
    with pytest.raises(ValueError, match="sz_decimals"):
        simulate(bars(["100", "100"]), funding(2), [1, 0], sz_decimals=precision, fee_bps=D(0), slippage_bps=D(0))


@pytest.mark.parametrize("capital", ["0", "-1", "NaN"])
def test_rejects_invalid_capital(capital: str) -> None:
    with pytest.raises(ValueError, match="initial_usdc"):
        simulate(
            bars(["100", "100"]),
            funding(2),
            [1, 0],
            initial_usdc=D(capital),
            sz_decimals=3,
            fee_bps=D(0),
            slippage_bps=D(0),
        )


@pytest.mark.parametrize("minimum", ["0", "-1", "NaN"])
def test_rejects_invalid_minimum(minimum: str) -> None:
    with pytest.raises(ValueError, match="min_notional"):
        simulate(
            bars(["100", "100"]),
            funding(2),
            [1, 0],
            min_notional=D(minimum),
            sz_decimals=3,
            fee_bps=D(0),
            slippage_bps=D(0),
        )


def test_rejects_nonchronological_bars() -> None:
    with pytest.raises(ValueError):
        simulate(
            tuple(reversed(bars(["100", "100"]))), funding(2), [1, 0], sz_decimals=3, fee_bps=D(0), slippage_bps=D(0)
        )


def test_rejects_funding_disorder() -> None:
    with pytest.raises(ValueError, match="Funding"):
        simulate(
            bars(["100", "100"]), tuple(reversed(funding(2))), [1, 0], sz_decimals=3, fee_bps=D(0), slippage_bps=D(0)
        )


def test_drawdown_includes_initial_capital_and_exit_cost() -> None:
    result = simulate(
        bars(["100", "100", "100"]), funding(3), [1, 0, 0], sz_decimals=3, fee_bps=D(100), slippage_bps=D(100)
    )
    assert result.max_drawdown == D("-.0098")


def test_short_funding_is_a_credit() -> None:
    result = simulate(
        bars(["100", "100", "100"]), funding(3, ".01"), [-1, 0, 0], sz_decimals=3, fee_bps=D(0), slippage_bps=D(0)
    )
    assert (result.funding_paid, result.equity[-1]) == (D("-.25"), D("100.25"))
