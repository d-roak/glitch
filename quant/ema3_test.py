from __future__ import annotations

import json
from dataclasses import replace
from decimal import Decimal
from pathlib import Path

import pytest

from quant.cli import main
from quant.data import Candle, Dataset, Funding, save_dataset
from quant.ema3 import evaluate_ema3

MINUTE = 60_000
HOUR = 60 * MINUTE


def history(prior: int, last: int) -> Dataset:
    closes = [100] * 38 + [prior, last] + [10_000] * 20
    candles = tuple(
        Candle(index * MINUTE, (index + 1) * MINUTE, price, price, price, price, Decimal(0), 0)
        for index, value in enumerate(closes)
        for price in (Decimal(value),)
    )
    return Dataset("testnet", "BTC", "1m", 0, HOUR, HOUR, candles, (Funding(0, Decimal(0), Decimal(0)),))


@pytest.mark.parametrize(
    ("prior", "last", "signal", "previous_ema", "ema"),
    [
        (98, 102, "long", "99", "100.5"),
        (102, 98, "short", "101", "99.5"),
        (98, 99, "none", "99", "99"),
        (102, 104, "none", "101", "102.5"),
        (100, 102, "long", "100", "101"),
    ],
)
def test_crossing_uses_only_the_thirty_closed_bars(
    prior: int, last: int, signal: str, previous_ema: str, ema: str
) -> None:
    dataset = history(prior, last)
    cutoff = 40 * MINUTE
    report = evaluate_ema3(dataset, as_of_ms=cutoff)
    assert report.signal == signal
    assert report.previous_ema == Decimal(previous_ema)
    assert report.ema == Decimal(ema)
    assert report.window_start_ms == 10 * MINUTE
    assert report.as_of_ms == cutoff
    modified = replace(
        dataset,
        candles=tuple(
            candle if 10 <= i < 40 else replace(candle, close=Decimal(50), low=Decimal(50))
            for i, candle in enumerate(dataset.candles)
        ),
    )
    assert evaluate_ema3(modified, as_of_ms=cutoff) == report


@pytest.mark.parametrize("cutoff", [0, 29 * MINUTE, HOUR + MINUTE, 40 * MINUTE + 1])
def test_rejects_an_unavailable_or_unaligned_cutoff(cutoff: int) -> None:
    with pytest.raises(ValueError, match="cutoff"):
        evaluate_ema3(history(98, 102), as_of_ms=cutoff)


def test_cli_validates_the_archive_and_prints_a_read_only_signal(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    path = tmp_path / "history.json"
    save_dataset(history(98, 102), path)
    args = ["evaluate-ema3", "--dataset", str(path), "--as-of-ms", str(40 * MINUTE)]
    assert main(args) == 0
    report = json.loads(capsys.readouterr().out)
    assert (report["network"], report["coin"], report["signal"], report["live_eligible"]) == (
        "testnet",
        "BTC",
        "long",
        False,
    )
    broken = json.loads(path.read_text())
    broken["candles"].pop(15)
    path.write_text(json.dumps(broken))
    with pytest.raises(ValueError, match="Incomplete candle coverage"):
        main(args)
    with pytest.raises(SystemExit) as error:
        main([*args, "--live"])
    assert error.value.code == 2


def test_rejects_noninteger_cutoff_from_decoded_input() -> None:
    with pytest.raises(ValueError, match="integer millisecond timestamp"):
        evaluate_ema3(history(98, 102), as_of_ms=json.loads("2400000.0"))


def test_rejects_wrong_interval() -> None:
    with pytest.raises(ValueError, match="1m"):
        evaluate_ema3(replace(history(98, 102), interval="5m"), as_of_ms=40 * MINUTE)
