"""Offline Python reference vectors for the future Rust statistics port."""

from __future__ import annotations

import json
from collections.abc import Sequence
from dataclasses import asdict, replace
from decimal import Decimal, localcontext
from pathlib import Path

import pytest

from quant.data import Candle, Funding
from quant.experiment import evaluate
from quant.experiment_test import dataset
from quant.paper import simulate
from quant.paper_test import HOUR, bars, funding
from quant.statistics import trade_statistics

D = Decimal
FIXTURE = Path(__file__).with_name("statistics_parity_v1.json")


def trade_vector(
    candles: Sequence[Candle],
    events: Sequence[Funding],
    signals: Sequence[float],
    fee_bps: Decimal,
    slippage_bps: Decimal,
    *,
    credit: bool,
) -> dict[str, object]:
    result = simulate(
        candles, events, signals, sz_decimals=3, fee_bps=fee_bps, slippage_bps=slippage_bps, credit_funding=credit
    )
    return {
        "input": {
            "candles": [asdict(candle) for candle in candles],
            "funding": [asdict(event) for event in events],
            "credit_funding": credit,
            "paper_result": asdict(result),
        },
        "expected": asdict(trade_statistics(result, candles, events, credit_funding=credit)),
    }


def reference_vectors() -> str:
    cases: dict[str, object] = {}
    with localcontext(prec=28, rounding="ROUND_HALF_EVEN"):
        for jitter in (0, 10):
            for credit in (False, True):
                candles = bars(["100", "100", "110", "90", "100"])
                events = tuple(Funding(i * HOUR + jitter, D(".001"), D(0)) for i in range(5))
                cases[f"flip_funding_{jitter}_credit_{str(credit).lower()}"] = trade_vector(
                    candles, events, [1, -1, -1, 0, 0], D(9), D(2), credit=credit
                )
        for name, prices, signals, fee in (
            ("gross_win_net_loss", ["100", "100", "100.01"], [1, 1, 0], D(9)),
            ("flat", ["100", "100", "100"], [0, 0, 0], D(9)),
            ("single_win", ["100", "100", "110"], [1, 1, 0], D(0)),
            (
                "loss_streak_broken_by_breakeven",
                ["100", "100", "90", "100", "100", "110", "120"],
                [1, -1, 1, -1, 1, 0, 0],
                D(0),
            ),
        ):
            cases[name] = trade_vector(bars(prices), funding(len(prices)), signals, fee, D(0), credit=True)

        original = dataset(503)
        changed = replace(
            original,
            candles=original.candles[:402]
            + tuple(replace(bar, open=D(200), high=D(210), low=D(190), close=D(200)) for bar in original.candles[402:]),
        )
        report = evaluate(original, sz_decimals=3)
        perturbed = evaluate(changed, sz_decimals=3)
        assert perturbed["selection"] == report["selection"]
        assert perturbed["selected_candidate"] == report["selected_candidate"]
        assert report["live_eligible"] is perturbed["live_eligible"] is False
        split = {
            "candle_count": len(original.candles),
            "start_ms": original.start_ms,
            "interval_ms": HOUR,
            **{
                name: report[name]
                for name in ("split_indices", "holdout_start_ms", "selected_candidate", "selection", "holdout")
            },
        }

    return (
        json.dumps({"schema_version": 1, "trades": cases, "chronological_split": split}, indent=2, default=str) + "\n"
    )


def test_statistics_match_frozen_python_vectors() -> None:
    assert reference_vectors() == FIXTURE.read_text(encoding="utf-8")


@pytest.mark.parametrize("defect", ["no_candles", "odd_fills", "same_side", "wrong_size", "not_reduce_only", "equity"])
def test_statistics_reject_invalid_round_trip_accounting(defect: str) -> None:
    candles = bars(["100", "100", "110"])
    events = funding(3)
    result = simulate(candles, events, [1, 1, 0], sz_decimals=3, fee_bps=D(0), slippage_bps=D(0))
    entry, exit_trade = result.trades
    match defect:
        case "no_candles":
            candles = ()
        case "odd_fills":
            result = replace(result, trades=(entry,))
        case "same_side":
            result = replace(result, trades=(entry, replace(exit_trade, side=entry.side)))
        case "wrong_size":
            result = replace(result, trades=(entry, replace(exit_trade, quantity=entry.quantity + D(1))))
        case "not_reduce_only":
            result = replace(result, trades=(entry, replace(exit_trade, reduce_only=False)))
        case "equity":
            result = replace(result, equity=(*result.equity[:-1], result.equity[-1] + D(".01")))
    message = {
        "no_candles": "complete entry/exit pairs",
        "odd_fills": "complete entry/exit pairs",
        "equity": "does not reconcile",
    }.get(defect, "matched opposite-side")
    with pytest.raises(ValueError, match=message):
        trade_statistics(result, candles, events)
