from __future__ import annotations

import json
import time
from dataclasses import replace
from decimal import Decimal
from pathlib import Path

import pytest

from quant import data, ibs
from quant.carry_experiment import _hash
from quant.data import HOUR_MS, Candle, Dataset, Funding
from quant.ibs import FILES, METADATA, evaluate_ibs, run_ibs, simulate_ibs

D = Decimal
PRECISIONS = {"BTC": 3, "ETH": 3, "SOL": 3}


def basket(count: int = 120, *, start_hour: int = 0) -> dict[str, Dataset]:
    result: dict[str, Dataset] = {}
    for coin, day_close in (("BTC", 90), ("ETH", 110), ("SOL", 100)):
        bars = tuple(
            Candle(
                hour * HOUR_MS,
                (hour + 1) * HOUR_MS,
                D(100),
                D(120),
                D(80),
                D(day_close if hour % 24 == 23 else 100),
                D(1),
                1,
            )
            for hour in range(start_hour, start_hour + count)
        )
        funding = tuple(Funding(hour * HOUR_MS, D(0), D(0)) for hour in range(start_hour, start_hour + count))
        result[coin] = Dataset(
            "mainnet", coin, "1h", bars[0].start_ms, bars[-1].end_ms, bars[-1].end_ms + 1, bars, funding
        )
    return result


def test_daily_pair_uses_prior_complete_day_and_counts_pair_once() -> None:
    result = simulate_ibs(basket(), PRECISIONS)
    assert result.statistics.trades == 3
    assert result.days[0].entry_ms == 24 * HOUR_MS
    assert result.days[0].exit_ms == 48 * HOUR_MS
    assert (result.days[0].long_coin, result.days[0].short_coin) == ("BTC", "ETH")
    assert result.days[0].ibs == {"BTC": D("0.25"), "ETH": D("0.75"), "SOL": D("0.5")}


def test_repeated_ranking_pays_four_fills_each_day_and_reconciles_cash() -> None:
    result = simulate_ibs(basket(), PRECISIONS)
    assert result.days[0].long_quantity == result.days[0].short_quantity == D(".249")
    assert result.days[0].net_pnl_usdc == D("-.06474")
    assert result.statistics.fees_usdc == D(".04482") * 3
    assert result.statistics.net_trade_pnls == (D("-.06474"),) * 3
    assert result.equity[-1] == D(100) + sum(result.statistics.net_trade_pnls)
    assert result.statistics.max_losing_streak == 3
    assert result.statistics.profit_factor == 0


@pytest.mark.parametrize("mode", ["zero_range", "tie_low", "tie_high"])
def test_any_zero_range_or_tied_extreme_stays_completely_flat(mode: str) -> None:
    datasets = basket()
    sol = datasets["SOL"]
    if mode == "zero_range":
        bars = tuple(replace(bar, open=D(100), high=D(100), low=D(100), close=D(100)) for bar in sol.candles)
    else:
        source = datasets["BTC" if mode == "tie_low" else "ETH"]
        bars = source.candles
    datasets["SOL"] = replace(sol, candles=bars)
    result = simulate_ibs(datasets, PRECISIONS)
    assert result.statistics.trades == 0
    assert result.statistics.fees_usdc == result.statistics.funding_paid_usdc == 0
    assert result.equity == (D(100),)
    assert all(
        day.status == ("flat_zero_range" if mode == "zero_range" else "flat_tied_extreme") for day in result.days
    )


def test_partial_edges_and_delay_use_same_past_complete_UTC_day() -> None:
    datasets = basket(120, start_hour=19)
    base = simulate_ibs(datasets, PRECISIONS)
    delayed = simulate_ibs(datasets, PRECISIONS, delay_hours=1)
    assert (base.days[0].entry_ms, base.days[0].exit_ms) == (48 * HOUR_MS, 72 * HOUR_MS)
    assert (delayed.days[0].entry_ms, delayed.days[0].exit_ms) == (49 * HOUR_MS, 73 * HOUR_MS)
    assert base.days[0].ibs == delayed.days[0].ibs
    assert (base.leading_omitted_hours, base.trailing_omitted_hours) == (29, 19)
    assert (delayed.leading_omitted_hours, delayed.trailing_omitted_hours) == (30, 18)


def test_ranking_and_realized_first_pair_cannot_see_later_candles() -> None:
    original = basket()
    altered = dict(original)
    btc = altered["BTC"]
    altered["BTC"] = replace(
        btc, candles=tuple(replace(bar, close=D(119)) if i >= 49 else bar for i, bar in enumerate(btc.candles))
    )
    assert simulate_ibs(original, PRECISIONS).days[0] == simulate_ibs(altered, PRECISIONS).days[0]


@pytest.mark.parametrize(("precision", "reason"), [(0, "skipped_both_minimum"), (1, "skipped_both_imbalance")])
def test_one_bad_lot_skips_both_legs(precision: int, reason: str) -> None:
    result = simulate_ibs(basket(), {**PRECISIONS, "BTC": precision})
    assert all(day.status == reason for day in result.days)
    assert result.statistics.trades == 0
    assert result.statistics.fees_usdc == result.statistics.funding_paid_usdc == 0


def test_entry_funding_excluded_terminal_funding_included_exactly_once_across_reentry() -> None:
    datasets = basket()
    btc = datasets["BTC"]
    datasets["BTC"] = replace(
        btc,
        funding=tuple(
            replace(event, rate=D(1) if i == 24 else D(".01") if i == 48 else D(0))
            for i, event in enumerate(btc.funding)
        ),
    )
    result = simulate_ibs(datasets, PRECISIONS)
    assert result.days[0].net_pnl_usdc == D("-.06474") - D(".249")
    assert result.statistics.funding_paid_usdc == D(".249")
    assert result.days[1].net_pnl_usdc is not None and result.days[1].net_pnl_usdc > D("-.07")


def test_stress_discards_funding_receipts_but_retains_debits() -> None:
    datasets = basket(49)
    eth = datasets["ETH"]
    datasets["ETH"] = replace(
        eth, funding=tuple(replace(event, rate=D(".01") if i == 48 else D(0)) for i, event in enumerate(eth.funding))
    )
    base, stress = simulate_ibs(datasets, PRECISIONS), simulate_ibs(datasets, PRECISIONS, stress=True)
    assert base.statistics.funding_paid_usdc == D("-.249")
    assert stress.statistics.funding_paid_usdc == 0
    btc = datasets["BTC"]
    datasets["BTC"] = replace(btc, funding=datasets["ETH"].funding)
    assert simulate_ibs(datasets, PRECISIONS, stress=True).statistics.funding_paid_usdc == D(".249")


def test_delayed_funding_excludes_shifted_entry_and_includes_shifted_exit() -> None:
    datasets = basket(74, start_hour=19)
    btc = datasets["BTC"]
    datasets["BTC"] = replace(
        btc,
        funding=tuple(
            replace(
                event,
                rate=D(1) if event.time_ms == 49 * HOUR_MS else D(".01") if event.time_ms == 73 * HOUR_MS else D(0),
            )
            for event in btc.funding
        ),
    )
    result = simulate_ibs(datasets, PRECISIONS, delay_hours=1)
    assert result.statistics.trades == 1
    assert result.statistics.funding_paid_usdc == D(".249")
    assert result.days[0].net_pnl_usdc == D("-.31374")


def test_short_sleeve_insolvency_cannot_be_rescued_by_other_leg_gain() -> None:
    datasets = basket(49)
    for coin in ("BTC", "ETH"):
        value = datasets[coin]
        datasets[coin] = replace(
            value,
            candles=tuple(
                replace(bar, high=D(401), close=D(401)) if i == 30 else bar for i, bar in enumerate(value.candles)
            ),
        )
    with pytest.raises(ValueError, match="insolvent"):
        simulate_ibs(datasets, PRECISIONS)


def test_drawdown_uses_simultaneous_shared_equity_not_individual_sleeve() -> None:
    datasets = basket(49)
    for coin in ("BTC", "ETH"):
        value = datasets[coin]
        datasets[coin] = replace(
            value,
            candles=tuple(
                replace(bar, high=D(140), close=D(140)) if i >= 24 else bar for i, bar in enumerate(value.candles)
            ),
        )
    result = simulate_ibs(datasets, PRECISIONS)
    assert result.statistics.drawdown_pct > -1
    assert result.days[0].net_pnl_usdc == D("-.06474")


def test_terminal_candle_extremes_after_exit_do_not_cause_insolvency() -> None:
    datasets = basket(49)
    eth = datasets["ETH"]
    datasets["ETH"] = replace(eth, candles=eth.candles[:-1] + (replace(eth.candles[-1], high=D(10000)),))
    assert simulate_ibs(datasets, PRECISIONS).statistics.trades == 1


@pytest.mark.parametrize("fault", ["missing", "coin", "inactive", "future", "precision", "window", "gap"])
def test_rejects_malformed_inputs(fault: str) -> None:
    datasets, precision = basket(), dict(PRECISIONS)
    btc = datasets["BTC"]
    if fault == "missing":
        del datasets["SOL"]
    elif fault == "coin":
        datasets["BTC"] = replace(btc, coin="ETH")
    elif fault == "inactive":
        datasets["BTC"] = replace(btc, candles=(replace(btc.candles[0], volume=D(0)),) + btc.candles[1:])
    elif fault == "future":
        datasets["BTC"] = replace(btc, fetched_at_ms=time.time_ns() // 1_000_000 + 100_000)
    elif fault == "precision":
        precision["BTC"] = True
    elif fault == "window":
        datasets["BTC"] = ibs._slice(btc, 1, len(btc.candles))
    else:
        datasets["BTC"] = replace(btc, candles=btc.candles[:20] + btc.candles[21:])
    with pytest.raises(ValueError):
        simulate_ibs(datasets, precision)


@pytest.mark.parametrize(("stress", "delay"), [("false", 0), (False, True), (False, 2)])
def test_rejects_invalid_modes(stress: object, delay: object) -> None:
    with pytest.raises(ValueError, match="boolean stress"):
        simulate_ibs(basket(), PRECISIONS, stress=stress, delay_hours=delay)  # type: ignore[arg-type]


def cached_inputs(root: Path) -> None:
    metadata = root / METADATA
    metadata.parent.mkdir(parents=True)
    metadata.write_text(
        json.dumps({"collateralToken": 0, "universe": [{"name": coin, "szDecimals": 3} for coin in PRECISIONS]})
    )
    (root / "datasets").mkdir()
    for coin, dataset in basket(4800, start_hour=19).items():
        data.save_dataset(dataset, root / FILES[coin])


def test_full_study_counts_pairs_and_resets_blocks_with_contained_warmup() -> None:
    result = evaluate_ibs(basket(4800, start_hour=19), PRECISIONS)
    base = result["base"]
    blocks = result["blocks"]
    assert isinstance(base, dict) and base["statistics"]["trades"] == 198
    assert isinstance(blocks, list) and len(blocks) == 5
    for block in blocks:
        assert block["base"]["statistics"]["trades"] == 38
        assert block["base"]["equity"][0] == 100
        assert block["base"]["days"][0]["entry_ms"] - block["start_ms"] == 29 * HOUR_MS
    assert result["status"] == "rejected"
    assert result["live_eligible"] is result["consistent_return_demonstrated"] is False


def test_runner_declares_before_evaluation_and_replays_without_network(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    cached_inputs(tmp_path)
    output = tmp_path / "run"
    actual = ibs.evaluate_ibs

    def guarded(datasets: dict[str, Dataset], precisions: dict[str, int]) -> dict[str, object]:
        declaration = json.loads((output / "declaration.json").read_text())
        assert len(declaration["inputs"]) == 4 and declaration["code_sha256"]["ibs.py"]
        return actual(datasets, precisions)

    def forbidden(*args: object, **kwargs: object) -> object:
        pytest.fail("IBS research must make no network requests")

    monkeypatch.setattr(ibs, "evaluate_ibs", guarded)
    monkeypatch.setattr(data, "_post", forbidden)
    summary = run_ibs(tmp_path, output)
    snapshots = {path.name: (path.read_bytes(), path.stat().st_mtime_ns) for path in output.iterdir()}
    assert summary["complete"] and summary["request_attempts"] == 0
    assert run_ibs(tmp_path, output, replay=True) == summary
    assert snapshots == {path.name: (path.read_bytes(), path.stat().st_mtime_ns) for path in output.iterdir()}
    with pytest.raises(ValueError, match="already exists"):
        run_ibs(tmp_path, output)


@pytest.mark.parametrize("fault", ["report", "extra", "declaration", "input", "symlink"])
def test_exact_replay_rejects_tampering_even_for_untestable_case(tmp_path: Path, fault: str) -> None:
    output = tmp_path / "run"
    result = run_ibs(tmp_path, output)
    assert not result["complete"] and result["status"] == "untestable"
    assert run_ibs(tmp_path, output, replay=True) == result
    if fault == "report":
        (output / "result.json").write_text("{}")
    elif fault == "extra":
        (output / "extra").write_text("x")
    elif fault == "declaration":
        (output / "declaration.json").write_text("{}")
    elif fault == "input":
        (tmp_path / "datasets").mkdir()
        (tmp_path / FILES["BTC"]).write_text("{}")
    else:
        (output / "result.json").rename(output / "old.json")
        (output / "result.json").symlink_to(output / "old.json")
    with pytest.raises(ValueError):
        run_ibs(tmp_path, output, replay=True)


def test_symlinked_input_directory_rejected(tmp_path: Path) -> None:
    (tmp_path / "actual").mkdir()
    (tmp_path / "datasets").symlink_to(tmp_path / "actual", target_is_directory=True)
    with pytest.raises(ValueError, match="symlink"):
        run_ibs(tmp_path, tmp_path / "run")
    assert not (tmp_path / "run").exists()


def test_missing_replay_directory_never_created(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="existing output"):
        run_ibs(tmp_path, tmp_path / "absent", replay=True)
    assert not (tmp_path / "absent").exists()


@pytest.mark.parametrize("fault", ["code", "source"])
def test_replay_rejects_changed_code_or_source_declaration(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, fault: str
) -> None:
    output = tmp_path / "run"
    run_ibs(tmp_path, output)
    if fault == "code":
        monkeypatch.setattr(ibs, "_hash", lambda path: "0" * 64 if path.name == "ibs.py" else _hash(path))
    else:
        monkeypatch.setattr(ibs, "SOURCE", "https://example.invalid/changed")
    with pytest.raises(ValueError, match="declaration differs"):
        run_ibs(tmp_path, output, replay=True)


def test_oversized_input_rejected_before_any_evaluation(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    (tmp_path / "datasets").mkdir()
    (tmp_path / FILES["BTC"]).write_bytes(b"x" * 101)
    monkeypatch.setattr("quant.carry_experiment.MAX_BYTES", 100)
    with pytest.raises(ValueError, match="size limit"):
        run_ibs(tmp_path, tmp_path / "run")
    assert not (tmp_path / "run").exists()


def test_structurally_valid_future_completed_window_is_rejected() -> None:
    datasets = basket()
    offset = (time.time_ns() // 1_000_000 // HOUR_MS + 24) * HOUR_MS
    shifted = {
        coin: replace(
            value,
            start_ms=value.start_ms + offset,
            end_ms=value.end_ms + offset,
            fetched_at_ms=value.fetched_at_ms + offset,
            candles=tuple(
                replace(bar, start_ms=bar.start_ms + offset, end_ms=bar.end_ms + offset) for bar in value.candles
            ),
            funding=tuple(replace(event, time_ms=event.time_ms + offset) for event in value.funding),
        )
        for coin, value in datasets.items()
    }
    with pytest.raises(ValueError, match="future"):
        simulate_ibs(shifted, PRECISIONS)
