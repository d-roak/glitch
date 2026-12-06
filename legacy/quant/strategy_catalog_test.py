from dataclasses import replace
from decimal import Decimal as D
from pathlib import Path

import pytest

from quant.candidates import ALL_CANDIDATES, signals_for
from quant.cli import main
from quant.data import INTERVAL_MS, Candle, Dataset, Funding, save_dataset
from quant.ema_vwap_preview import DAY_MS, STEP_MS, assess, public_preview
from quant.published import SOURCES
from quant.published import signals_for as published_signals
from quant.strategy_catalog import evaluate, strategies


def bars(start: int, step: int, closes: list[int]) -> tuple[Candle, ...]:
    return tuple(
        Candle(start + i * step, start + (i + 1) * step, D(close), D(close), D(close), D(close), D(1), 1)
        for i, close in enumerate(closes)
    )


def test_catalog_preserves_declared_rules(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    step = INTERVAL_MS["1h"]
    candles = bars(0, step, [100 + i % 19 for i in range(220)])
    funding = tuple(Funding(bar.start_ms, D("0.001"), D(0)) for bar in candles)
    dataset = Dataset("mainnet", "BTC", "1h", 0, candles[-1].end_ms, candles[-1].end_ms, candles, funding)
    assert {rule.name for rule in strategies()} == {*ALL_CANDIDATES, *SOURCES, "ema_vwap_3"}
    for name in ALL_CANDIDATES:
        assert tuple(row.direction for row in evaluate(dataset, name)) == signals_for(candles, funding, name)
    for name in ("btc_session_reversal", "connors_r2_hourly"):
        assert tuple(row.direction for row in evaluate(dataset, name)) == published_signals(dataset, name)
    with pytest.raises(ValueError, match="requires ETH"):
        evaluate(dataset, "eth_session_reversal")
    with pytest.raises(ValueError, match="Unknown strategy"):
        evaluate(dataset, "pair")
    output = tmp_path / "source.json"
    save_dataset(dataset, output)
    assert main(["strategies"]) == 0
    assert "ema_vwap_3" in capsys.readouterr().out
    assert main(["strategy-signals", "--dataset", str(output), "--strategy", "trend_8_32"]) == 0
    assert '"completed_at_ms"' in capsys.readouterr().out


def test_preview_keeps_full_session_and_uses_three_minute_cutoff() -> None:
    session = DAY_MS
    completed = bars(0, STEP_MS, [100] * 480 + [80] * 250 + [100, 100, 60])
    prior = assess(completed[:-1], completed_at_ms=completed[-2].end_ms)
    latest = assess(completed, completed_at_ms=completed[-1].end_ms)
    assert latest.session_start_ms == session
    assert latest.session_vwap == D("80.079051383399209486166007905138339920948616600791")
    assert prior.direction == 1
    assert latest.direction == latest.entry == -1


def test_preview_rejects_bad_coverage_and_never_crosses_midnight() -> None:
    rows = bars(0, STEP_MS, [100] * 480 + [110, 70])
    assert assess(rows[:-1], completed_at_ms=rows[-2].end_ms).entry == 0
    for invalid in (rows[1:], rows[:42] + rows[43:], rows[:-1], rows + rows[-1:]):
        with pytest.raises(ValueError, match="coverage|gap"):
            assess(invalid, completed_at_ms=rows[-1].end_ms)
    with pytest.raises(ValueError, match="OHLC"):
        assess(rows[:-1] + (replace(rows[-1], high=D(1)),), completed_at_ms=rows[-1].end_ms)
    with pytest.raises(ValueError, match="aligned"):
        assess(rows, completed_at_ms=rows[-1].end_ms + 1)


@pytest.mark.parametrize("failure", [None, "symbol", "delay"])
def test_public_preview_requests_only_closed_btc_bars(monkeypatch: pytest.MonkeyPatch, failure: str | None) -> None:
    rows = bars(0, STEP_MS, [100] * 480 + [110, 70])
    boundary = rows[-1].end_ms
    now = boundary + 12345
    checked = boundary + STEP_MS if failure == "delay" else now
    clock = iter((now * 1_000_000, checked * 1_000_000))
    monkeypatch.setattr("quant.ema_vwap_preview.time.time_ns", lambda: next(clock))

    def post(network: str, payload: dict[str, object]) -> list[object]:
        assert network == "mainnet"
        assert payload == {
            "type": "candleSnapshot",
            "req": {"coin": "BTC", "interval": "3m", "startTime": 0, "endTime": boundary - 1},
        }
        return [
            dict(
                t=bar.start_ms,
                T=bar.end_ms - 1,
                s="ETH" if failure == "symbol" else "BTC",
                i="3m",
                o=str(bar.open),
                h=str(bar.high),
                l=str(bar.low),
                c=str(bar.close),
                v=str(bar.volume),
                n=bar.trades,
            )
            for bar in rows
        ]

    monkeypatch.setattr("quant.data._post", post)
    if failure == "symbol":
        with pytest.raises(ValueError, match="symbol or interval"):
            public_preview("mainnet")
    elif failure == "delay":
        with pytest.raises(ValueError, match="next decision boundary"):
            public_preview("mainnet")
    else:
        assert public_preview("mainnet").completed_at_ms == boundary


def test_midnight_cutoff_uses_the_preceding_session() -> None:
    rows = bars(0, STEP_MS, [100] * 480 + [80] * 479 + [90])
    report = assess(rows, completed_at_ms=2 * DAY_MS)
    assert report.session_start_ms == DAY_MS
    assert report.direction == report.entry == 1
    assert assess(rows[480:] + bars(2 * DAY_MS, STEP_MS, [50]), completed_at_ms=2 * DAY_MS + STEP_MS).entry == 0


def test_zero_volume_has_no_direction_and_cannot_seed_entry() -> None:
    rows = bars(0, STEP_MS, [100] * 480 + [90, 80])
    rows = rows[:-2] + (replace(rows[-2], volume=D(0)), rows[-1])
    empty = assess(rows[:-1], completed_at_ms=rows[-2].end_ms)
    assert (empty.session_vwap, empty.direction, empty.entry) == (None, 0, 0)
    assert assess(rows, completed_at_ms=rows[-1].end_ms).entry == 0


def test_cached_ema_signal_agrees_with_pure_preview() -> None:
    rows = bars(0, STEP_MS, [100] * 480 + [80] * 19 + [90])
    step = INTERVAL_MS["1h"]
    cutoff = rows[-1].end_ms
    dataset = Dataset(
        "mainnet", "BTC", "3m", 0, cutoff, cutoff, rows, tuple(Funding(t, D(0), D(0)) for t in range(0, cutoff, step))
    )
    (row,) = evaluate(dataset, "ema_vwap_3")
    result = assess(rows, completed_at_ms=cutoff)
    assert (row.completed_at_ms, row.direction, row.entry) == (cutoff, result.direction, result.entry)
