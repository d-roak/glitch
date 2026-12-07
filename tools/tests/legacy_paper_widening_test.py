"""Archived Polymarket paper entries must show a wider edge for each new clip."""

from decimal import Decimal
from importlib import import_module
from pathlib import Path

import pytest
from hypothesis import example, given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"


@settings(derandomize=True, database=None, max_examples=24, deadline=None)
@given(first_cents=st.integers(75, 85), change_cents=st.integers(-3, 3))
@example(first_cents=80, change_cents=0)
def test_repeat_paper_clip_requires_strictly_wider_edge(first_cents: int, change_cents: int) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        paper = import_module("quant.polymarket")
        fixtures = import_module("quant.polymarket_test")

    market = fixtures.market()
    start = fixtures.NOW
    first_probability = str(Decimal(first_cents).scaleb(-2))
    portfolio, first = paper.incremental_entry(
        market,
        fixtures.book(market),
        fixtures.probability(market, first_probability),
        paper.PaperPortfolio(Decimal(30)),
        side="up",
        now_ms=start,
    )
    assert first is not None

    later = start + 60_000
    next_probability = str(Decimal(first_cents + change_cents).scaleb(-2))
    updated, second = paper.incremental_entry(
        market,
        fixtures.book(market, now_ms=later),
        fixtures.probability(market, next_probability, now_ms=later),
        portfolio,
        side="up",
        now_ms=later,
    )
    if change_cents > 0:
        assert second is not None
        assert updated.entries[:-1] == portfolio.entries
    else:
        assert second is None
        assert updated == portfolio


@settings(derandomize=True, database=None, max_examples=16, deadline=None)
@given(cost_cents=st.integers(200, 300), next_cents=st.integers(75, 85))
@example(cost_cents=200, next_cents=80)
def test_legacy_clip_without_edge_reserves_cash_but_blocks_a_followup(cost_cents: int, next_cents: int) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        paper = import_module("quant.polymarket")
        fixtures = import_module("quant.polymarket_test")

    market = fixtures.market()
    start = fixtures.NOW
    cost = Decimal(cost_cents).scaleb(-2)
    entry = paper.PaperEntry(market.condition_id, market.rule_hash, "up", start, cost, Decimal(5))
    portfolio = paper.PaperPortfolio(Decimal(30), (entry,))
    later = start + 60_000
    updated, second = paper.incremental_entry(
        market,
        fixtures.book(market, now_ms=later),
        fixtures.probability(market, str(Decimal(next_cents).scaleb(-2)), now_ms=later),
        portfolio,
        side="up",
        now_ms=later,
    )
    assert second is None
    assert updated == portfolio
    assert updated.spent == cost
