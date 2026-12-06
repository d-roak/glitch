import math
import random
from dataclasses import replace
from decimal import Decimal
from statistics import mean, variance

import pytest

from quant.polymarket import Market, PaperPortfolio, ProbabilityBounds, incremental_entry
from quant.polymarket_fair_value import VerifiedPrice, twap_scenario_up
from quant.polymarket_test import book, market, scenario

D = Decimal


def evidence(m: Market, start: int, end: int, value: str = "100") -> VerifiedPrice:
    return VerifiedPrice(m.condition_id, m.rule_hash, m.oracle, start, end, end, D(value), True)


def evaluate(
    m: Market, now: int, opening: VerifiedPrice, closing: VerifiedPrice | None = None, *, price: str = "102"
) -> ProbabilityBounds:
    return twap_scenario_up(
        m,
        opening=opening,
        closing=closing,
        futures_price=D(price),
        oracle_price=D("102"),
        futures_source_ms=now,
        oracle_source_ms=now,
        now_ms=now,
        volatility_per_sqrt_second=D(1),
        basis_uncertainty=D(3),
        twap_uncertainty=D(1),
        probability_uncertainty=D("0.02"),
    )


@pytest.mark.parametrize(
    "change",
    [
        {"verified": False},
        {"rule_hash": "d" * 64},
        {"oracle": "binance_candle"},
        {"condition_id": "0x" + "e" * 64},
        {"start_ms": 900_001},
        {"through_ms": 929_999},
        {"received_ms": 930_001},
    ],
)
def test_rejects_bad_partial_window(change: dict[str, object]) -> None:
    m = replace(market(), start_ms=60_000, end_ms=960_000)
    closing = evidence(m, 900_000, 930_000)
    with pytest.raises(ValueError):
        evaluate(m, 930_000, evidence(m, 0, m.start_ms), replace(closing, **change))  # type: ignore[arg-type]


def test_requires_verified_opening_and_partial() -> None:
    m = replace(market(), start_ms=60_000, end_ms=960_000)
    opening = evidence(m, 0, m.start_ms)
    with pytest.raises(ValueError):
        evaluate(m, 800_000, replace(opening, verified=False))
    with pytest.raises(ValueError):
        evaluate(m, 930_000, opening)
    with pytest.raises(ValueError):
        evaluate(m, 800_000, replace(opening, value=D(101)))


def test_paper_entry_consumes_bounds_and_preserves_fee_accounting() -> None:
    m = replace(market(), start_ms=60_000, end_ms=960_000)
    now = 890_000
    bounds = evaluate(m, now, evidence(m, 0, m.start_ms), price="105")
    assert bounds.label == "uncalibrated_twap_scenario"
    with pytest.raises(ValueError):
        replace(bounds, live_eligible=True)
    portfolio, order = incremental_entry(
        m, book(m, price="0.40", now_ms=now), bounds, PaperPortfolio(D(10)), side="up", now_ms=now
    )
    assert order is not None
    assert (order.shares, order.fee, portfolio.spent) == (D(5), D("0.084"), D("2.084"))
    assert portfolio.entries[0].net_edge == bounds.lower - D("2.084") / D(5)


def test_hourly_matches_plain_terminal_normal() -> None:
    m = replace(market(), end_ms=3_600_000, oracle="binance_candle", twap_seconds=0)
    bounds = evaluate(m, 3_580_000, evidence(m, 0, 0))
    plain = scenario(m, now=3_580_000, future="102", basis="3")
    assert (bounds.lower, bounds.upper) == (plain.lower, plain.upper)


def test_rejects_stale_or_future_point_prices() -> None:
    m = replace(market(), start_ms=60_000, end_ms=960_000)
    for source_ms in (797_999, 800_001):
        with pytest.raises(ValueError, match="future or stale"):
            twap_scenario_up(
                m,
                opening=evidence(m, 0, m.start_ms),
                closing=None,
                futures_price=D(102),
                oracle_price=D(102),
                futures_source_ms=source_ms,
                oracle_source_ms=800_000,
                now_ms=800_000,
                volatility_per_sqrt_second=D(1),
                basis_uncertainty=D(3),
                twap_uncertainty=D(1),
                probability_uncertainty=D("0.02"),
            )


@pytest.mark.parametrize("phase", ["pre-window", "partial-close", "partial-open"])
def test_matches_monte_carlo_with_geometric_control(phase: str) -> None:
    m = replace(market(), start_ms=60_000, end_ms=960_000)
    opening = evidence(m, 0, m.start_ms)
    if phase == "pre-window":
        now = 885_000
        closing = None
        segments = [(15, 0), *[(1, 1 / 60)] * 60]
        center = 2.0
        analytic_variance = 35.0
        assert analytic_variance == 75 - 2 * 60 / 3
    elif phase == "partial-close":
        now = 930_000
        closing = evidence(m, 900_000, now, "105")
        segments = [(1, 1 / 60)] * 30
        center = 3.5
        analytic_variance = 2.5
    else:
        now = 30_000
        opening = evidence(m, 0, now, "92")
        closing = None
        segments = [*[(1, -1 / 60)] * 30, (840, 0), *[(1, 1 / 60)] * 60]
        center = 5.0
        analytic_variance = 877.5
        # A future realized strike must not leak into a pre-open decision.
        m = replace(m, strike=D(210))

    bounds = evaluate(m, now, opening, closing)
    # Integrate each simulated price path with the trapezoid rule. For the control,
    # use the corresponding weighted geometric ratio of exp(price_noise / 100).
    # Its log is Gaussian with exactly known variance on the trapezoidal grid.
    grid_variance = sum(
        dt * (weight / 2 + sum(later for _, later in segments[index + 1 :])) ** 2
        for index, (dt, weight) in enumerate(segments)
    )
    geometric_mean = math.exp(grid_variance / 20_000)
    coefficient = 35 / math.sqrt(grid_variance)
    rng = random.Random(7100)
    shocks: list[float] = []
    lower: list[float] = []
    upper: list[float] = []
    increments = [(math.sqrt(dt), weight) for dt, weight in segments]
    for _ in range(16_000):
        point = shock = 0.0
        for step, weight in increments:
            next_point = point + rng.gauss(0, step)
            shock += weight * (point + next_point) / 2
            point = next_point
        control = coefficient * (math.exp(shock / 100) - geometric_mean)
        shocks.append(shock)
        lower.append(float(center + shock - 4 > 0) - control)
        upper.append(float(center + shock + 4 > 0) - control)
    assert variance(shocks) == pytest.approx(analytic_variance, rel=0.035)
    assert float(bounds.lower) == pytest.approx(max(0, mean(lower) - 0.02), abs=0.012)
    assert float(bounds.upper) == pytest.approx(min(1, mean(upper) + 0.02), abs=0.012)


def test_partial_window_supports_millisecond_decisions() -> None:
    m = replace(market(), start_ms=60_000, end_ms=960_000)
    bounds = evaluate(m, 930_001, evidence(m, 0, m.start_ms), evidence(m, 900_000, 930_001))
    assert bounds.lower < bounds.upper
