from __future__ import annotations

import json
from dataclasses import replace
from decimal import Decimal
from pathlib import Path

import pytest

from quant.batch import Block, consistency_reasons, cross_market_pass, evaluate_trial, run_batch
from quant.experiment_test import dataset
from quant.statistics import Statistics

D = Decimal


def good_stats() -> Statistics:
    return Statistics(D(2), D(-1), 40, D(60), D(45), D(2), D(1), D(-1), D(-1), 2, D(1), D(0), ())


@pytest.mark.parametrize(
    "bad, reason",
    [
        (replace(good_stats(), drawdown_pct=D(-6)), "drawdown"),
        (replace(good_stats(), return_pct=D(-1)), "return"),
    ],
)
def test_rejects_stress_failure_even_when_base_is_profitable(bad: Statistics, reason: str) -> None:
    stats = good_stats()
    blocks = tuple(Block(i, i + 1, stats, stats) for i in range(5))
    assert any(reason in item for item in consistency_reasons(stats, bad, blocks))


@pytest.mark.parametrize(
    "bad, reason",
    [
        (replace(good_stats(), trades=29), "30"),
        (replace(good_stats(), profit_factor=None), "undefined"),
        (replace(good_stats(), profit_factor=D("1.19")), "1.2"),
    ],
)
def test_rejects_insufficient_trade_evidence(bad: Statistics, reason: str) -> None:
    stats = good_stats()
    blocks = tuple(Block(i, i + 1, stats, stats) for i in range(5))
    assert any(reason in item for item in consistency_reasons(bad, stats, blocks))


def test_requires_four_positive_blocks_in_each_cost_case() -> None:
    stats = good_stats()
    bad = replace(stats, return_pct=D(0))
    blocks = tuple(Block(i, i + 1, bad if i < 2 else stats, bad if i < 2 else stats) for i in range(5))
    assert len(consistency_reasons(stats, stats, blocks)) == 2


def test_rejects_wrong_block_count_and_accepts_declared_gate() -> None:
    stats = good_stats()
    with pytest.raises(ValueError, match="five"):
        consistency_reasons(stats, stats, ())
    assert consistency_reasons(stats, stats, tuple(Block(i, i + 1, stats, stats) for i in range(5))) == ()


def test_consistency_requires_seven_of_eleven_including_missing_markets() -> None:
    six = {"BTC", "ETH", "SOL", "xyz:GOLD", "xyz:SILVER", "xyz:CL"}
    assert cross_market_pass(six) is False
    assert cross_market_pass(six | {"xyz:COPPER"}) is True


def test_rejects_unknown_market() -> None:
    with pytest.raises(ValueError, match="Unknown"):
        cross_market_pass({"FAKE"})


def test_rejects_short_history() -> None:
    with pytest.raises(ValueError, match="1000"):
        evaluate_trial(dataset(), "trend_8_32", sz_decimals=3)


def test_rejects_unobserved_liquidity() -> None:
    sample = dataset(1000)
    with pytest.raises(ValueError, match="liquidity"):
        evaluate_trial(
            replace(sample, candles=(replace(sample.candles[0], volume=Decimal(0)),) + sample.candles[1:]),
            "trend_8_32",
            sz_decimals=3,
        )


def test_results_are_reproducible_with_five_contiguous_blocks() -> None:
    sample = dataset(1000)
    first = evaluate_trial(sample, "trend_8_32", sz_decimals=3)
    assert first == evaluate_trial(sample, "trend_8_32", sz_decimals=3)
    assert len(first.blocks) == 5
    assert first.blocks[0].start_ms == sample.start_ms
    assert first.blocks[-1].end_ms == sample.end_ms
    assert all(a.end_ms == b.start_ms for a, b in zip(first.blocks, first.blocks[1:], strict=False))


def test_no_data_reports_every_unavailable_market_without_promotion(tmp_path: Path) -> None:
    output = tmp_path / "run"
    summary = run_batch(tmp_path, output)
    assert summary["completed_trials"] == 0
    assert summary["live_eligible"] is False
    assert (output / "declaration.json").is_file()
    declaration = json.loads((output / "declaration.json").read_text())
    assert declaration["schema_version"] == 2
    assert declaration["terminal_policy"] == "last_covered_open_after_boundary_funding_no_new_entry"
    with pytest.raises(FileExistsError):
        run_batch(tmp_path, output)
