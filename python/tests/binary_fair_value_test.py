from __future__ import annotations

from dataclasses import asdict, replace
from decimal import Decimal
from pathlib import Path

import pytest
from glitch.models.binary_fair_value import TECHNIQUE_ID, ProbabilityBounds, scenario_up

from quant.polymarket import Market, PaperPortfolio, incremental_entry
from quant.polymarket import ProbabilityBounds as LegacyBounds
from quant.polymarket_research import NOW, _book, _market, run_scenarios, synthetic_regime

D = Decimal
VOLATILITY = D("0.03")


def bounds(
    market: Market,
    *,
    now_ms: int = NOW,
    futures_offset: int = 0,
    oracle_offset: int = 0,
    volatility: Decimal = VOLATILITY,
) -> ProbabilityBounds:
    return scenario_up(
        market,
        futures_price=D("100.5"),
        oracle_price=D("100.4"),
        futures_source_ms=now_ms + futures_offset,
        oracle_source_ms=now_ms + oracle_offset,
        now_ms=now_ms,
        volatility_per_sqrt_second=volatility,
        basis_uncertainty=D("0.2"),
        twap_uncertainty=D("0.1"),
        probability_uncertainty=D("0.05"),
    )


def test_fair_value_matches_current_legacy_report_rows(tmp_path: Path) -> None:
    report = tmp_path / "scenarios.json"
    frozen = run_scenarios(report)
    assert TECHNIQUE_ID == "fair_value.scenario_up@1"
    rows = frozen["cases"]
    assert isinstance(rows, list) and len(rows) == 180
    probability_rows = [row for row in rows if row["kind"] == "basis_probability"]
    assert len(probability_rows) == 36
    for index, row in enumerate(probability_rows, 1):
        interval = row["interval_seconds"]
        market = _market(row["asset"], interval, index, synthetic_regime(interval, D(row["regime"]["fee_rate"])))
        actual = asdict(bounds(market))
        actual.update(lower=str(actual["lower"]), upper=str(actual["upper"]))
        assert actual == row["details"]


@pytest.mark.parametrize("offset", [-2001, 1])
def test_each_price_must_be_fresh(offset: int) -> None:
    market = _market("BTC", 300, 1, synthetic_regime(300, D("0.07")))
    with pytest.raises(ValueError, match="future or stale"):
        bounds(market, futures_offset=offset)
    with pytest.raises(ValueError, match="future or stale"):
        bounds(market, oracle_offset=offset)


def test_refuses_boundary_of_final_averaging_window() -> None:
    market = _market("BTC", 300, 1, synthetic_regime(300, D("0.07")))
    assert bounds(market, now_ms=239_999).live_eligible is False
    with pytest.raises(ValueError, match="final averaging window"):
        bounds(market, now_ms=240_000)


def test_estimator_refuses_precision_loss() -> None:
    market = _market("BTC", 300, 1, synthetic_regime(300, D("0.07")))
    with pytest.raises(ValueError, match="round-trip through float"):
        bounds(market, volatility=D("0.0300000000000000000001"))


def test_bounds_bind_to_the_exact_paper_contract_and_preserve_costs() -> None:
    market = _market("BTC", 300, 1, synthetic_regime(300, D("0.07")))
    portfolio = PaperPortfolio(D(20))
    book = _book(market, "up", "0.50")
    probability = LegacyBounds(**asdict(bounds(market)))
    with pytest.raises(ValueError, match="bind"):
        incremental_entry(market, book, replace(probability, rule_hash="a" * 64), portfolio, side="up", now_ms=NOW)
    updated, order = incremental_entry(market, book, probability, portfolio, side="up", now_ms=NOW)
    assert order is not None
    assert order.shares == D(5)
    assert order.fee == D("0.087500")
    assert updated.spent == D("2.587500")
    assert portfolio.spent == D(0)
