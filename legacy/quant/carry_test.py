from __future__ import annotations

from dataclasses import replace
from decimal import Decimal

import pytest

from quant.carry import simulate_carry
from quant.data import HOUR_MS, Candle, Funding

D = Decimal


def bars(prices: tuple[int, ...] = (100, 100, 100)) -> tuple[Candle, ...]:
    return tuple(
        Candle(i * HOUR_MS, (i + 1) * HOUR_MS, D(price), D(price), D(price), D(price), D(1), 1)
        for i, price in enumerate(prices)
    )


def events(count: int = 3, rate: str = "0") -> tuple[Funding, ...]:
    return tuple(Funding(i * HOUR_MS, D(rate), D(0)) for i in range(count))


def test_flat_prices_without_funding_lose_fees_and_slippage() -> None:
    result = simulate_carry(bars(), bars(), events(), sz_decimals=3)
    assert result.return_pct < 0
    assert result.final_equity_usdc == D(100) + result.basis_pnl_usdc - result.fees_usdc
    assert result.basis_pnl_usdc < 0
    assert result.quantity == D("0.249")
    assert result.fees_usdc == D("0.05727")
    assert result.final_equity_usdc == D("99.92281")


def test_positive_funding_is_real_revenue_after_all_costs() -> None:
    result = simulate_carry(bars(), bars(), events(rate="0.01"), sz_decimals=3)
    assert result.funding_received_usdc == D("0.498")
    assert result.return_pct == D("0.42081")
    assert result.final_equity_usdc == 100 + result.basis_pnl_usdc + result.funding_received_usdc - result.fees_usdc


def test_negative_funding_debits_the_short() -> None:
    result = simulate_carry(bars(), bars(), events(rate="-0.01"), sz_decimals=3)
    assert result.funding_received_usdc == D("-0.498")
    assert result.return_pct == D("-0.57519")


def test_stress_keeps_carry_revenue_but_increases_execution_costs() -> None:
    base = simulate_carry(bars(), bars(), events(rate="0.01"), sz_decimals=3)
    stress = simulate_carry(bars(), bars(), events(rate="0.01"), sz_decimals=3, stress=True)
    assert stress.funding_received_usdc == base.funding_received_usdc > 0
    assert stress.fees_usdc > base.fees_usdc
    assert stress.basis_pnl_usdc < base.basis_pnl_usdc
    assert stress.return_pct < base.return_pct


def test_zero_positive_funding_diagnostic_retains_negative_payments() -> None:
    funding = (Funding(0, D(100), D(0)), Funding(HOUR_MS, D("0.02"), D(0)), Funding(2 * HOUR_MS, D("-0.01"), D(0)))
    result = simulate_carry(bars(), bars(), funding, sz_decimals=3, credit_funding=False)
    assert result.funding_received_usdc == D("-0.249")
    assert result.return_pct < 0


def test_initial_boundary_funding_is_not_earned_but_terminal_boundary_is() -> None:
    funding = (Funding(0, D(100), D(0)), Funding(HOUR_MS, D(0), D(0)), Funding(2 * HOUR_MS, D("0.01"), D(0)))
    result = simulate_carry(bars(), bars(), funding, sz_decimals=3)
    assert result.funding_received_usdc == result.quantity
    assert result.entry_ms == 0 and result.exit_ms == 2 * HOUR_MS


def test_first_hour_post_entry_funding_is_earned_and_post_exit_funding_is_not() -> None:
    funding = (
        Funding(1, D("0.01"), D(0)),
        Funding(HOUR_MS, D(0), D(0)),
        Funding(2 * HOUR_MS + 1, D(100), D(0)),
    )
    result = simulate_carry(bars(), bars(), funding, sz_decimals=3)
    assert result.funding_received_usdc == result.quantity


def test_funding_uses_perp_open_as_explicit_oracle_proxy() -> None:
    result = simulate_carry(bars(), bars((100, 110, 120)), events(rate="0.01"), sz_decimals=3)
    assert result.funding_received_usdc == result.quantity * D("2.3")


def test_basis_widening_can_overwhelm_positive_funding() -> None:
    result = simulate_carry(bars(), bars((100, 110, 120)), events(rate="0.01"), sz_decimals=3)
    assert result.basis_pnl_usdc < -result.funding_received_usdc
    assert result.return_pct < 0
    assert result.basis_pnl_usdc == result.spot_pnl_usdc + result.perp_pnl_usdc


def test_hedged_spot_gain_cannot_rescue_independent_perp_margin() -> None:
    with pytest.raises(ValueError, match="independent perpetual margin"):
        simulate_carry(bars((100, 1000, 1000)), bars((100, 1000, 1000)), events(), sz_decimals=3)


def test_intrabar_high_is_checked_before_potential_funding_rescue() -> None:
    perp = (replace(bars()[0], high=D(500)),) + bars()[1:]
    funding = (Funding(1, D(100), D(0)),) + events()[1:]
    with pytest.raises(ValueError, match="independent perpetual margin"):
        simulate_carry(bars(), perp, funding, sz_decimals=3)


def test_margin_checked_after_negative_funding() -> None:
    with pytest.raises(ValueError, match="independent perpetual margin"):
        simulate_carry(bars(), bars(), events(rate="-4"), sz_decimals=3)


def test_high_after_terminal_exit_cannot_liquidate_closed_short() -> None:
    perp = bars()[:-1] + (replace(bars()[-1], high=D(5000)),)
    assert simulate_carry(bars(), perp, events(), sz_decimals=3).return_pct < 0


def test_common_lot_rounding_respects_spot_spending_including_fee() -> None:
    result = simulate_carry(bars((3, 3, 3)), bars((3, 3, 3)), events(), sz_decimals=0)
    unit_cost = D(3) * D("1.0002") * D("1.0007")
    assert result.quantity * unit_cost <= 25 < (result.quantity + 1) * unit_cost
    assert result.quantity == result.quantity.to_integral_value()


@pytest.mark.parametrize("spot_prices,perp_prices", [((1000, 1000), (1000, 1000)), ((100, 100), (10, 10))])
def test_rejects_rounding_or_one_leg_below_minimum(spot_prices: tuple[int, ...], perp_prices: tuple[int, ...]) -> None:
    with pytest.raises(ValueError, match="10 USDC"):
        simulate_carry(bars(spot_prices), bars(perp_prices), events(2), sz_decimals=0 if spot_prices[0] == 1000 else 3)


@pytest.mark.parametrize("precision", [-1, 7, True])
def test_rejects_invalid_precision(precision: int) -> None:
    with pytest.raises(ValueError, match="sz_decimals"):
        simulate_carry(bars(), bars(), events(), sz_decimals=precision)


@pytest.mark.parametrize("side", ["spot", "perp"])
def test_rejects_inactive_candles_on_either_leg(side: str) -> None:
    inactive = (replace(bars()[0], volume=D(0), trades=0),) + bars()[1:]
    with pytest.raises(ValueError, match="liquidity"):
        simulate_carry(
            inactive if side == "spot" else bars(), inactive if side == "perp" else bars(), events(), sz_decimals=3
        )


def test_rejects_missing_funding_without_fabricating_zero() -> None:
    with pytest.raises(ValueError, match="funding coverage"):
        simulate_carry(bars(), bars(), events()[:-1], sz_decimals=3)


def test_rejects_candle_gap() -> None:
    with pytest.raises(ValueError, match="Candle gap"):
        simulate_carry(bars(), (bars()[0], bars()[0], bars()[2]), events(), sz_decimals=3)


def test_rejects_malformed_prices() -> None:
    invalid = (replace(bars()[0], high=D(90)),) + bars()[1:]
    with pytest.raises(ValueError, match="OHLC"):
        simulate_carry(invalid, bars(), events(), sz_decimals=3)


def test_rejects_mismatched_counts_and_too_short_history() -> None:
    with pytest.raises(ValueError, match="matching hourly"):
        simulate_carry(bars()[:1], bars()[:1], events(1), sz_decimals=3)
    with pytest.raises(ValueError, match="matching hourly"):
        simulate_carry(bars()[:2], bars(), events(), sz_decimals=3)


def test_results_are_reproducible_and_report_fee_proxy() -> None:
    first = simulate_carry(bars(), bars(), events(), sz_decimals=3)
    assert first == simulate_carry(bars(), bars(), events(), sz_decimals=3)
    assert "proxy" in first.fee_accounting
    assert first.perp_min_buffer_usdc > 0
    assert first.drawdown_pct < 0


def test_spot_exit_below_minimum_cannot_be_treated_as_perp_reduce_only() -> None:
    with pytest.raises(ValueError, match="spot exit.*10 USDC"):
        simulate_carry(bars((100, 100, 30)), bars((100, 100, 30)), events(), sz_decimals=3)


def test_extreme_initial_basis_cannot_create_unfunded_perp_notional() -> None:
    with pytest.raises(ValueError, match="entry notional.*cash"):
        simulate_carry(bars(), bars((1000, 1000, 1000)), events(), sz_decimals=3)


def test_reduce_only_perp_exit_may_be_below_minimum() -> None:
    result = simulate_carry(bars(), bars((100, 100, 30)), events(), sz_decimals=3)
    assert result.return_pct > 0
