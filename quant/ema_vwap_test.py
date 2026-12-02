from __future__ import annotations

import json
import time
from dataclasses import replace
from decimal import Decimal as D
from pathlib import Path

import pytest

from quant.cli import main
from quant.data import HOUR_MS, INTERVAL_MS, Candle, Dataset, Funding, save_dataset
from quant.ema_vwap import DAY, signals
from quant.paper import Bracket, simulate


def candle(start: int, step: int, price: int = 100) -> Candle:
    mark = D(price)
    return Candle(start, start + step, mark, mark, mark, mark, D(1), 1)


def test_signal_is_prefix_invariant_and_vwap_resets_at_midnight() -> None:
    step = INTERVAL_MS["3m"]
    bars = tuple(candle(DAY + i * step, step, price) for i, price in enumerate([100] * 8 + [120, 110]))
    # EMA at bar 9 is 104, above the first session VWAP (102.22...).
    # In the next session VWAP is 110, above the continuing EMA (105.2).
    bars = tuple(replace(bar, start_ms=bar.start_ms - 9 * step, end_ms=bar.end_ms - 9 * step) for bar in bars)
    assert signals(bars) == (0,) * 8 + (1, -1)
    assert signals(bars[:-1]) == signals(bars)[:-1]


@pytest.mark.parametrize(("direction", "expected"), [(1, D("98.999901")), (-1, D("100.999899"))])
def test_bracket_uses_stop_when_both_hit_and_charges_costs(direction: int, expected: D) -> None:
    bars = [candle(i * HOUR_MS, HOUR_MS) for i in range(4)]
    bars[1] = replace(bars[1], high=D(103), low=D(97))
    events = tuple(Funding(i * HOUR_MS + 1, D(".001"), D(0)) for i in range(4))
    result = simulate(
        bars,
        events,
        [direction] * 4,
        sz_decimals=4,
        fee_bps=D(5),
        slippage_bps=D(10),
        bracket=Bracket(D(".02"), D(".01")),
    )
    entry, exit = result.trades
    assert exit.price == expected
    assert result.funding_paid == D(direction) * entry.quantity * D(".1")
    assert result.equity[-1] == D(100) + (
        D(direction) * entry.quantity * (exit.price - entry.price) - entry.fee - exit.fee - result.funding_paid
    )


def test_reversal_precedes_intrabar_checks_and_gap_stop_uses_open() -> None:
    bars = [candle(i * HOUR_MS, HOUR_MS, price) for i, price in enumerate([100, 100, 100, 110, 110])]
    events = tuple(Funding(i * HOUR_MS, D(0), D(0)) for i in range(5))
    result = simulate(
        bars,
        events,
        [1, -1, -1, -1, -1],
        sz_decimals=4,
        fee_bps=D(0),
        slippage_bps=D(0),
        bracket=Bracket(D(".02"), D(".01")),
    )
    assert [(trade.timestamp_ms // HOUR_MS, trade.side, trade.price) for trade in result.trades] == [
        (1, "buy", D(100)),
        (2, "sell", D(100)),
        (2, "sell", D(100)),
        (3, "buy", D(110)),
    ]


def test_cli_runs_latest_cache_and_rejects_modified_artifact(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    end = time.time_ns() // 1_000_000 // DAY * DAY
    start = end - 10 * DAY
    step = INTERVAL_MS["3m"]
    cache, output = tmp_path / "cache.json", tmp_path / "study"
    dataset = Dataset(
        "mainnet",
        "BTC",
        "3m",
        start,
        end,
        end,
        tuple(candle(t, step, 80000 + (i % 20) * 50) for i, t in enumerate(range(start, end, step))),
        tuple(Funding(t, D(".00001"), D(0)) for t in range(start, end, HOUR_MS)),
    )
    save_dataset(dataset, cache)
    args = ["research-ema-vwap", "--output", str(output)]
    assert main([*args, "--dataset", str(cache)]) == 0
    original = capsys.readouterr().out
    report = json.loads(original)
    assert len(report["selection"]["trials"]) == 4
    assert report["holdout"]["round_trips"] > 0
    assert report["live_eligible"] is False
    selected_before = (output / "selection.json").read_bytes()
    variant_cache = tmp_path / "variant.json"
    variant_output = tmp_path / "variant"
    holdout_start = end - 2 * DAY
    variant_bars = tuple(
        candle(bar.start_ms, step, 80000) if bar.start_ms >= holdout_start else bar for bar in dataset.candles
    )
    save_dataset(replace(dataset, candles=variant_bars), variant_cache)
    assert main(["research-ema-vwap", "--dataset", str(variant_cache), "--output", str(variant_output)]) == 0
    assert (variant_output / "selection.json").read_bytes() == selected_before
    assert json.loads(capsys.readouterr().out)["holdout"] != report["holdout"]

    wrong_market = tmp_path / "eth.json"
    save_dataset(replace(dataset, coin="ETH"), wrong_market)
    with pytest.raises(ValueError, match="mainnet BTC"):
        main(["research-ema-vwap", "--dataset", str(wrong_market), "--output", str(tmp_path / "rejected")])
    cache.unlink()
    assert main([*args, "--replay"]) == 0
    assert original == capsys.readouterr().out
    with (output / "selection.json").open("a") as handle:
        handle.write(" ")
    with pytest.raises(ValueError, match="selection"):
        main([*args, "--replay"])
