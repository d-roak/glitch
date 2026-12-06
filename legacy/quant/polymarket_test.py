from __future__ import annotations

from dataclasses import replace
from decimal import Decimal

import pytest

from quant.polymarket import (
    Book,
    Level,
    Market,
    PaperEntry,
    PaperPortfolio,
    ProbabilityBounds,
    complete_set,
    estimate_buy,
    fee_for,
    incremental_entry,
    scenario_up,
    threshold_dominance,
)

D = Decimal
NOW = 100_000


def market() -> Market:
    return Market(
        "BTC",
        "0x" + "a" * 64,
        "1",
        "2",
        0,
        900_000,
        D("100"),
        "chainlink_twap60",
        60,
        "b" * 64,
        D("0.01"),
        D("5"),
        D("0.07"),
        1,
        True,
    )


def book(instrument: Market, side: str = "up", *, price: str = "0.50", size: str = "100", now_ms: int = NOW) -> Book:
    return Book(
        instrument.condition_id,
        instrument.token_for(side),
        now_ms,
        now_ms,
        (Level(D("0.01"), D("100")),),
        (Level(D(price), D(size)),),
    )


def probability(instrument: Market, lower: str = "0.8", *, now_ms: int = NOW) -> ProbabilityBounds:
    return ProbabilityBounds(
        instrument.condition_id, instrument.rule_hash, now_ms, D(lower), D("0.9"), "supplied_probability_bounds"
    )


@pytest.mark.parametrize(
    "changes",
    [
        {"asset": "DOGE"},
        {"end_ms": 600_000},
        {"up_token": "2"},
        {"condition_id": "a"},
        {"rule_hash": "unknown"},
        {"strike": D("0")},
        {"fee_rate": D("NaN")},
        {"fee_exponent": True},
        {"twap_seconds": 30},
        {"oracle": "hyperliquid"},
        {"tick_size": D("0.03")},
        {"up_inclusive": 1},
        {"min_shares": D("0")},
    ],
)
def test_market_rejects_invalid_identity_rules_and_arithmetic(changes: dict[str, object]) -> None:
    with pytest.raises(ValueError):
        replace(market(), **changes)  # type: ignore[arg-type]


def test_hourly_binance_contract_is_a_distinct_allowed_payoff() -> None:
    hourly = replace(market(), end_ms=3_600_000, oracle="binance_candle", twap_seconds=0)
    assert hourly.interval_seconds == 3600


def test_unknown_outcome_is_not_silently_down() -> None:
    with pytest.raises(ValueError):
        market().token_for("yes")


@pytest.mark.parametrize("price,size", [("0", "1"), ("1", "1"), ("0.5", "0"), ("NaN", "1"), ("1e-100", "1")])
def test_level_rejects_invalid_or_extreme_decimals(price: str, size: str) -> None:
    with pytest.raises(ValueError):
        Level(D(price), D(size))


def test_book_rejects_crossed_or_disordered_levels() -> None:
    original = book(market())
    with pytest.raises(ValueError):
        replace(original, bids=(Level(D("0.6"), D(10)),))
    with pytest.raises(ValueError):
        replace(original, asks=(Level(D("0.6"), D(10)), Level(D("0.5"), D(10))))


def test_buy_fee_is_additive_collateral_not_a_share_deduction() -> None:
    instrument = market()
    result = estimate_buy(instrument, book(instrument), D(100), now_ms=NOW)
    assert (result.shares, result.notional, result.fee, result.total_cost) == (D(100), D(50), D("1.75"), D("51.75"))


def test_buy_walks_depth_and_rounds_each_fee_up() -> None:
    instrument = market()
    quotes = replace(book(instrument), asks=(Level(D("0.40"), D(3)), Level(D("0.50"), D(10))))
    result = estimate_buy(instrument, quotes, D(5), now_ms=NOW)
    assert (result.notional, result.fee, result.total_cost, result.limit_price) == (
        D("2.20"),
        D("0.0854"),
        D("2.2854"),
        D("0.50"),
    )


@pytest.mark.parametrize("fault", ["depth", "stale", "future", "identity", "minimum", "expired", "precision"])
def test_buy_rejects_unexecutable_or_noncausal_quotes(fault: str) -> None:
    instrument = market()
    quotes = book(instrument)
    shares, now = D(5), NOW
    if fault == "depth":
        quotes = book(instrument, size="4")
    elif fault == "stale":
        quotes = replace(quotes, source_ms=NOW - 2001)
    elif fault == "future":
        quotes = replace(quotes, source_ms=NOW + 1, received_ms=NOW + 1)
    elif fault == "identity":
        quotes = replace(quotes, condition_id="0x" + "c" * 64)
    elif fault == "minimum":
        shares = D(4)
    elif fault == "expired":
        now = instrument.end_ms
    else:
        quotes = replace(quotes, asks=(Level(D("0.501"), D(100)),))
    with pytest.raises(ValueError):
        estimate_buy(instrument, quotes, shares, now_ms=now)


def test_fees_erase_apparent_complete_set_arbitrage() -> None:
    instrument = market()
    assert (
        complete_set(
            instrument, book(instrument, price="0.49"), book(instrument, "down", price="0.49"), D(5), now_ms=NOW
        )
        is None
    )


def test_complete_set_reports_conditional_floor_without_atomicity_claim() -> None:
    instrument = market()
    result = complete_set(
        instrument, book(instrument, price="0.45"), book(instrument, "down", price="0.45"), D(5), now_ms=NOW
    )
    assert result is not None
    assert (result.payout_floor, result.total_cost, result.net_floor) == (D(5), D("4.67326"), D("0.32674"))
    assert not result.atomic and not result.live_eligible


def test_complete_set_rejects_two_copies_of_same_outcome() -> None:
    instrument = market()
    with pytest.raises(ValueError):
        complete_set(instrument, book(instrument), book(instrument), D(5), now_ms=NOW)


def test_cross_timeframe_threshold_implication_requires_same_terminal_variable() -> None:
    low = market()
    high = replace(low, condition_id="0x" + "c" * 64, up_token="3", down_token="4", start_ms=600_000, strike=D(101))
    now = 650_000
    result = threshold_dominance(
        low, book(low, price="0.40", now_ms=now), high, book(high, "down", price="0.40", now_ms=now), D(5), now_ms=now
    )
    assert result is not None and result.payout_floor == D(5)


@pytest.mark.parametrize("fault", ["asset", "expiry", "tie", "strike", "oracle", "same_condition"])
def test_threshold_implication_rejects_unproven_payoff_matching(fault: str) -> None:
    low = market()
    high = replace(low, condition_id="0x" + "c" * 64, up_token="3", down_token="4", strike=D(101))
    if fault == "asset":
        high = replace(high, asset="ETH")
    elif fault == "expiry":
        high = replace(high, start_ms=300_000, end_ms=1_200_000)
    elif fault == "tie":
        high = replace(high, up_inclusive=False)
    elif fault == "strike":
        high = replace(high, strike=D(99))
    elif fault == "oracle":
        high = replace(high, oracle="binance_candle", twap_seconds=0, start_ms=0, end_ms=3_600_000)
    else:
        high = replace(high, condition_id=low.condition_id)
    with pytest.raises(ValueError):
        threshold_dominance(low, book(low), high, book(high, "down"), D(5), now_ms=NOW)


def scenario(instrument: Market, *, now: int = NOW, future: str = "100", basis: str = "1") -> ProbabilityBounds:
    return scenario_up(
        instrument,
        futures_price=D(future),
        oracle_price=D(100),
        futures_source_ms=now,
        oracle_source_ms=now,
        now_ms=now,
        volatility_per_sqrt_second=D(1),
        basis_uncertainty=D(basis),
        twap_uncertainty=D(1),
        probability_uncertainty=D("0.02"),
    )


def test_scenario_explicitly_brackets_uncertainty_and_is_never_live_eligible() -> None:
    bounds = scenario(market())
    assert D(0) < bounds.lower < D("0.5") < bounds.upper < D(1)
    assert bounds.label == "uncalibrated_normal_scenario"
    assert not bounds.live_eligible


def test_scenario_rejects_final_twap_window_and_uncovered_basis() -> None:
    instrument = market()
    with pytest.raises(ValueError):
        scenario(instrument, now=instrument.end_ms - 60_000)
    with pytest.raises(ValueError):
        scenario(instrument, future="102", basis="1")


def test_incremental_entries_have_equal_clips_fresh_edge_and_three_addition_cap() -> None:
    instrument = market()
    portfolio = PaperPortfolio(D(30))
    for index in range(3):
        now = NOW + index * 60_000
        portfolio, order = incremental_entry(
            instrument,
            book(instrument, now_ms=now),
            probability(instrument, ("0.70", "0.75", "0.80")[index], now_ms=now),
            portfolio,
            side="up",
            now_ms=now,
        )
        assert order is not None and order.shares == D(5)
    unchanged, order = incremental_entry(
        instrument,
        book(instrument, now_ms=NOW + 180_000),
        probability(instrument, now_ms=NOW + 180_000),
        portfolio,
        side="up",
        now_ms=NOW + 180_000,
    )
    assert order is None and unchanged == portfolio
    assert len(portfolio.entries) == 3


def test_incremental_threshold_is_after_fees_and_uncertainty() -> None:
    instrument = market()
    portfolio, order = incremental_entry(
        instrument, book(instrument), probability(instrument, "0.55"), PaperPortfolio(D(30)), side="up", now_ms=NOW
    )
    assert order is None and portfolio.spent == 0


def test_pending_and_cash_limits_block_entries() -> None:
    instrument = market()
    for portfolio in (PaperPortfolio(D(30), pending=True), PaperPortfolio(D(2))):
        unchanged, order = incremental_entry(
            instrument, book(instrument), probability(instrument), portfolio, side="up", now_ms=NOW
        )
        assert order is None and unchanged == portfolio


def test_incremental_cooldown_and_outcome_binding() -> None:
    instrument = market()
    portfolio, order = incremental_entry(
        instrument, book(instrument), probability(instrument), PaperPortfolio(D(30)), side="up", now_ms=NOW
    )
    assert order is not None
    same, order = incremental_entry(
        instrument, book(instrument), probability(instrument), portfolio, side="up", now_ms=NOW
    )
    assert same == portfolio and order is None
    with pytest.raises(ValueError):
        incremental_entry(
            instrument, book(instrument, "down"), probability(instrument), portfolio, side="down", now_ms=NOW
        )


@pytest.mark.parametrize("token", ["0", "01", "-1", "1.0", str(2**256), "9" * 79])
def test_rejects_noncanonical_outcome_tokens(token: str) -> None:
    with pytest.raises(ValueError):
        replace(market(), up_token=token)


@pytest.mark.parametrize("timestamp", [-1, True, 1.5, 2**54])
def test_rejects_invalid_timestamp_types_and_ranges(timestamp: object) -> None:
    with pytest.raises(ValueError):
        replace(book(market()), source_ms=timestamp)  # type: ignore[arg-type]


@pytest.mark.parametrize(
    "changes", [{"lower": D("0.91")}, {"upper": D("1.01")}, {"live_eligible": True}, {"label": "guaranteed"}]
)
def test_probability_bounds_reject_invalid_or_live_claims(changes: dict[str, object]) -> None:
    with pytest.raises(ValueError):
        replace(probability(market()), **changes)  # type: ignore[arg-type]


def test_fee_exponent_is_applied_and_fee_rounds_up_not_down() -> None:
    instrument = replace(market(), fee_exponent=2)
    assert fee_for(instrument, D("5"), D("0.5")) == D("0.02188")


def test_empty_ask_side_has_no_assumed_liquidity() -> None:
    instrument = market()
    with pytest.raises(ValueError, match="depth"):
        estimate_buy(instrument, replace(book(instrument), asks=()), D(5), now_ms=NOW)


def test_market_cannot_be_bought_before_start() -> None:
    instrument = replace(market(), start_ms=200_000, end_ms=1_100_000)
    with pytest.raises(ValueError, match="started"):
        estimate_buy(instrument, book(instrument), D(5), now_ms=NOW)


def test_complete_set_buffer_is_reserved_after_all_fees() -> None:
    instrument = market()
    result = complete_set(
        instrument,
        book(instrument, price="0.45"),
        book(instrument, "down", price="0.45"),
        D(5),
        now_ms=NOW,
        buffer_per_share=D("0.07"),
    )
    assert result is None


@pytest.mark.parametrize("up_inclusive", [False, True])
def test_threshold_payout_floor_includes_both_strike_equalities(up_inclusive: bool) -> None:
    low = replace(market(), up_inclusive=up_inclusive)
    high = replace(low, condition_id="0x" + "c" * 64, up_token="3", down_token="4", strike=D(101))
    plan = threshold_dominance(low, book(low, price="0.4"), high, book(high, "down", price="0.4"), D(5), now_ms=NOW)
    assert plan is not None
    for terminal in (D(99), low.strike, D("100.5"), high.strike, D(102)):
        lower_up = terminal >= low.strike if up_inclusive else terminal > low.strike
        higher_down = terminal < high.strike if up_inclusive else terminal <= high.strike
        assert D(int(lower_up) + int(higher_down)) * D(5) >= plan.payout_floor


@pytest.mark.parametrize("field", ["futures_source_ms", "oracle_source_ms"])
@pytest.mark.parametrize("offset", [-2001, 1])
def test_scenario_rejects_stale_or_future_independent_prices(field: str, offset: int) -> None:
    timestamps = {"futures_source_ms": NOW, "oracle_source_ms": NOW, field: NOW + offset}
    with pytest.raises(ValueError, match="future or stale"):
        scenario_up(
            market(),
            futures_price=D(100),
            oracle_price=D(100),
            now_ms=NOW,
            volatility_per_sqrt_second=D(1),
            basis_uncertainty=D(1),
            twap_uncertainty=D(1),
            probability_uncertainty=D("0.02"),
            **timestamps,
        )


def test_scenario_wider_basis_allowance_widens_not_improves_bounds() -> None:
    narrow = scenario(market())
    wide = scenario(market(), basis="5")
    assert wide.lower < narrow.lower and wide.upper > narrow.upper


def test_probability_bounds_must_match_condition_and_rule_hash() -> None:
    instrument = market()
    for bounds in (
        replace(probability(instrument), condition_id="0x" + "c" * 64),
        replace(probability(instrument), rule_hash="c" * 64),
    ):
        with pytest.raises(ValueError, match="bind"):
            incremental_entry(instrument, book(instrument), bounds, PaperPortfolio(D(30)), side="up", now_ms=NOW)


def test_incremental_down_uses_complement_of_upper_probability_bound() -> None:
    instrument = market()
    bounds = replace(probability(instrument), lower=D("0.1"), upper=D("0.2"))
    portfolio, order = incremental_entry(
        instrument, book(instrument, "down"), bounds, PaperPortfolio(D(30)), side="down", now_ms=NOW
    )
    assert order is not None and portfolio.entries[0].side == "down"


def test_incremental_requires_wider_edge_for_each_addition() -> None:
    instrument = market()
    portfolio, first = incremental_entry(
        instrument, book(instrument), probability(instrument, "0.56"), PaperPortfolio(D(30)), side="up", now_ms=NOW
    )
    assert first is not None
    now = NOW + 60_000
    unchanged, second = incremental_entry(
        instrument,
        book(instrument, now_ms=now),
        probability(instrument, "0.57", now_ms=now),
        portfolio,
        side="up",
        now_ms=now,
    )
    assert second is None and unchanged == portfolio
    added, second = incremental_entry(
        instrument,
        book(instrument, now_ms=now),
        probability(instrument, "0.58", now_ms=now),
        portfolio,
        side="up",
        now_ms=now,
    )
    assert second is not None and len(added.entries) == 2


@pytest.mark.parametrize("next_lower", ["0.79", "0.80", "0.81"])
def test_incremental_edge_must_exceed_last_accepted_edge(next_lower: str) -> None:
    instrument = market()
    portfolio, first = incremental_entry(
        instrument, book(instrument), probability(instrument, "0.80"), PaperPortfolio(D(30)), side="up", now_ms=NOW
    )
    assert first is not None
    now = NOW + 60_000
    updated, second = incremental_entry(
        instrument,
        book(instrument, now_ms=now),
        probability(instrument, next_lower, now_ms=now),
        portfolio,
        side="up",
        now_ms=now,
    )
    if next_lower == "0.81":
        assert second is not None and len(updated.entries) == 2
    else:
        assert second is None and updated == portfolio


def test_portfolio_spend_cap_is_shared_across_conditions() -> None:
    first = market()
    second = replace(first, condition_id="0x" + "c" * 64, up_token="3", down_token="4")
    portfolio, order = incremental_entry(
        first, book(first), probability(first), PaperPortfolio(D(3)), side="up", now_ms=NOW
    )
    assert order is not None
    unchanged, order = incremental_entry(second, book(second), probability(second), portfolio, side="up", now_ms=NOW)
    assert order is None and unchanged == portfolio


def test_legacy_entry_reserves_cash_but_cannot_support_an_addition() -> None:
    instrument = market()
    legacy = PaperEntry(instrument.condition_id, instrument.rule_hash, "up", NOW, D(2), D(5))
    portfolio = PaperPortfolio(D(30), (legacy,))
    now = NOW + 60_000
    unchanged, order = incremental_entry(
        instrument,
        book(instrument, now_ms=now),
        probability(instrument, now_ms=now),
        portfolio,
        side="up",
        now_ms=now,
    )
    assert order is None and unchanged == portfolio and unchanged.spent == D(2)


@pytest.mark.parametrize("fault", ["cash", "fourth", "side", "cooldown", "clock", "pending", "clip", "rule"])
def test_constructed_portfolios_cannot_bypass_risk_guards(fault: str) -> None:
    instrument = market()
    entry = PaperEntry(instrument.condition_id, instrument.rule_hash, "up", NOW, D(2), D(5))
    entries: tuple[PaperEntry, ...] = (entry,)
    budget = D(30)
    with pytest.raises(ValueError):
        if fault == "cash":
            budget = D(1)
        elif fault == "fourth":
            entries = tuple(replace(entry, entered_ms=NOW + index * 60_000) for index in range(4))
        elif fault == "side":
            entries += (replace(entry, entered_ms=NOW + 60_000, side="down"),)
        elif fault == "cooldown":
            entries += (replace(entry, entered_ms=NOW + 59_999),)
        elif fault == "clock":
            entries += (replace(entry, entered_ms=NOW - 1),)
        elif fault == "pending":
            PaperPortfolio(budget, entries, pending=1)  # type: ignore[arg-type]
        elif fault == "clip":
            entries = (replace(entry, shares=D(10)),)
        else:
            entries += (replace(entry, entered_ms=NOW + 60_000, rule_hash="c" * 64),)
        PaperPortfolio(budget, entries)


@pytest.mark.parametrize("tick", ["0.005", "0.0025"])
def test_supported_fractional_cent_tick_sizes(tick: str) -> None:
    instrument = replace(market(), tick_size=D(tick))
    estimate = estimate_buy(instrument, book(instrument), D(5), now_ms=NOW)
    assert estimate.total_cost == D("2.5875")
