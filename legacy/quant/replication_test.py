from __future__ import annotations

import json
from dataclasses import replace
from decimal import Decimal
from pathlib import Path

import pytest

from quant.data import HOUR_MS, Dataset, save_dataset
from quant.experiment_test import dataset
from quant.replication import TRIALS, evaluate_trial, run_replication


def test_intended_trial_count_is_frozen_including_unavailable_markets() -> None:
    assert len(TRIALS) == 42
    assert len({(trial.coin, trial.candidate) for trial in TRIALS}) == 42


def test_rejects_short_history() -> None:
    with pytest.raises(ValueError, match="1000"):
        evaluate_trial(dataset(100), "connors_r2_hourly", sz_decimals=5)


def test_rejects_unknown_candidate() -> None:
    with pytest.raises(ValueError, match="candidate"):
        evaluate_trial(dataset(1000), "unknown", sz_decimals=5)


def test_rejects_inactive_candle() -> None:
    sample = dataset(1000)
    sample = replace(sample, candles=(replace(sample.candles[0], volume=Decimal(0)),) + sample.candles[1:])
    with pytest.raises(ValueError, match="liquidity"):
        evaluate_trial(sample, "connors_r2_hourly", sz_decimals=5)


def test_evaluation_reproduces_statistics_and_exposes_controls() -> None:
    sample = dataset(1000)
    first = evaluate_trial(sample, "connors_r2_hourly", sz_decimals=5)
    assert first == evaluate_trial(sample, "connors_r2_hourly", sz_decimals=5)
    assert set(first.controls) == {"flat", "long", "short"}
    flat = first.controls["flat"]
    assert flat is not None and flat.return_pct == 0
    assert first.control_errors == {}
    assert len(first.blocks) == 5
    assert first.blocks[0].start_ms == sample.start_ms
    assert first.blocks[-1].end_ms == sample.end_ms
    assert all(block.start_ms % HOUR_MS == block.end_ms % HOUR_MS == 0 for block in first.blocks)
    assert first.passes is False


def test_no_data_preserves_all_trials_and_replay_is_read_only(tmp_path: Path) -> None:
    output = tmp_path / "replication"
    summary = run_replication(tmp_path, output)
    assert summary["intended_trials"] == 42
    assert summary["completed_trials"] == 0
    assert summary["live_eligible"] is False
    saved_summary = json.loads((output / "summary.json").read_text())
    assert saved_summary["breadth"]["connors_r2_hourly"] == {
        "intended_markets": 11,
        "completed_markets": 0,
        "historical_lead_markets": [],
        "classification": "no_historical_leads",
    }
    assert len(list(output.iterdir())) == 45
    before = {path.name: (path.read_bytes(), path.stat().st_mtime_ns) for path in output.iterdir()}
    assert run_replication(tmp_path, output, replay=True) == summary
    assert before == {path.name: (path.read_bytes(), path.stat().st_mtime_ns) for path in output.iterdir()}


def test_never_overwrites_existing_output(tmp_path: Path) -> None:
    output = tmp_path / "replication"
    output.mkdir()
    with pytest.raises(FileExistsError):
        run_replication(tmp_path, output)
    assert list(output.iterdir()) == []


@pytest.mark.parametrize("filename", ["summary.json", "BTC-connors_r2_hourly.json", "ledger.md", "declaration.json"])
def test_replay_rejects_modified_artifact(tmp_path: Path, filename: str) -> None:
    output = tmp_path / "replication"
    run_replication(tmp_path, output)
    (output / filename).write_text("corrupt")
    with pytest.raises(ValueError, match="differs"):
        run_replication(tmp_path, output, replay=True)
    assert (output / filename).read_text() == "corrupt"


def test_replay_rejects_extra_artifact(tmp_path: Path) -> None:
    output = tmp_path / "replication"
    run_replication(tmp_path, output)
    (output / "unexpected").write_text("unchanged")
    with pytest.raises(ValueError, match="artifact set"):
        run_replication(tmp_path, output, replay=True)


def test_replay_rejects_newly_available_input(tmp_path: Path) -> None:
    output = tmp_path / "replication"
    run_replication(tmp_path, output)
    source = tmp_path / TRIALS[0].dataset_file
    source.parent.mkdir()
    save_dataset(dataset(1000), source)
    with pytest.raises(ValueError, match="declaration differs"):
        run_replication(tmp_path, output, replay=True)


def test_source_hashes_exist_before_any_evaluation_and_no_network(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    def deny_network(*args: object, **kwargs: object) -> None:
        raise AssertionError("Offline replication contacted the network")

    monkeypatch.setattr("quant.data.urlopen", deny_network)
    output = tmp_path / "replication"
    run_replication(tmp_path, output)
    declaration = json.loads((output / "declaration.json").read_text())
    assert declaration["code_sha256"]["published.py"]
    assert declaration["source_declaration_sha256"]
    assert declaration["sources"]
    assert declaration["live_eligible"] is False


def test_rejects_symlink_inputs_before_creating_output(tmp_path: Path) -> None:
    source = tmp_path / TRIALS[0].dataset_file
    source.parent.mkdir()
    source.symlink_to(tmp_path / "absent")
    with pytest.raises(ValueError, match="symlinks"):
        run_replication(tmp_path, tmp_path / "output")
    assert not (tmp_path / "output").exists()


def intraday_sample(per_hour: int) -> Dataset:
    sample = dataset(336 * per_hour)
    bars = tuple(
        replace(bar, start_ms=bar.start_ms // per_hour, end_ms=bar.end_ms // per_hour) for bar in sample.candles
    )
    return replace(
        sample,
        interval="15m" if per_hour == 4 else "5m",
        end_ms=336 * HOUR_MS,
        candles=bars,
        funding=sample.funding[:336],
    )


def test_fifteen_minute_blocks_align_hours_and_cover_every_bar() -> None:
    sample = intraday_sample(4)
    trial = evaluate_trial(sample, "reversal_15m", sz_decimals=5)
    assert trial.blocks[0].start_ms == sample.start_ms
    assert trial.blocks[-1].end_ms == sample.end_ms
    assert all(block.start_ms % HOUR_MS == block.end_ms % HOUR_MS == 0 for block in trial.blocks)
    assert all(first.end_ms == second.start_ms for first, second in zip(trial.blocks, trial.blocks[1:], strict=False))
    assert trial.status == "exploratory_only"
    hypothetical_pass = replace(trial, reasons=())
    assert hypothetical_pass.passes
    assert hypothetical_pass.status == "exploratory_only"
    assert replace(hypothetical_pass, candidate="alvarez_rsi5_hourly").status == "historical_lead_only"


def test_inactive_source_bar_cannot_be_hidden_by_aggregation(tmp_path: Path) -> None:
    sample = intraday_sample(12)
    sample = replace(sample, candles=(replace(sample.candles[0], volume=Decimal(0), trades=0),) + sample.candles[1:])
    source = tmp_path / "reports/pairs-001/BTC-dataset.json"
    source.parent.mkdir(parents=True)
    save_dataset(sample, source)
    output = tmp_path / "replication"
    run_replication(tmp_path, output)
    trial = json.loads((output / "BTC-reversal_15m.json").read_text())
    assert trial["status"] == "untestable"
    assert "source five-minute" in trial["reasons"][0]


def test_five_minute_input_requires_cached_verified_precision(tmp_path: Path) -> None:
    source = tmp_path / "reports/pairs-001/BTC-dataset.json"
    source.parent.mkdir(parents=True)
    save_dataset(intraday_sample(12), source)
    output = tmp_path / "replication"
    run_replication(tmp_path, output)
    trial = json.loads((output / "BTC-reversal_15m.json").read_text())
    assert trial["status"] == "untestable"
    assert "metadata unavailable" in trial["reasons"][0]


@pytest.mark.parametrize("reason", ["market/network", "fields"])
def test_invalid_input_retains_trials_and_other_markets(tmp_path: Path, reason: str) -> None:
    source = tmp_path / TRIALS[0].dataset_file
    source.parent.mkdir()
    if reason == "market/network":
        save_dataset(replace(dataset(1000), coin="ETH"), source)
    else:
        source.write_text("{}")
    eth = next(spec for spec in TRIALS if spec.coin == "ETH")
    save_dataset(replace(dataset(1000), coin="ETH"), tmp_path / eth.dataset_file)
    output = tmp_path / "replication"
    summary = run_replication(tmp_path, output)
    assert summary["intended_trials"] == 42
    assert summary["completed_trials"] == 4
    for spec in TRIALS:
        if spec.dataset_file == TRIALS[0].dataset_file:
            trial = json.loads((output / f"BTC-{spec.candidate}.json").read_text())
            assert trial["status"] == "untestable"
            assert reason in trial["reasons"][0]
    assert run_replication(tmp_path, output, replay=True) == summary


def test_replay_rejects_symlink_result(tmp_path: Path) -> None:
    output = tmp_path / "replication"
    run_replication(tmp_path, output)
    result = output / "summary.json"
    backup = tmp_path / "backup.json"
    result.rename(backup)
    result.symlink_to(backup)
    with pytest.raises(ValueError, match="artifact differs"):
        run_replication(tmp_path, output, replay=True)


def test_rejects_nonexistent_data_root_before_writing(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="data root"):
        run_replication(tmp_path / "absent", tmp_path / "output")
    assert not (tmp_path / "output").exists()


def test_insolvent_short_control_does_not_discard_flat_candidate_results() -> None:
    sample = dataset(1000)
    candles = tuple(
        replace(bar, open=Decimal(100 + i), high=Decimal(100 + i), low=Decimal(100 + i), close=Decimal(100 + i))
        for i, bar in enumerate(sample.candles)
    )
    sample = replace(
        sample, candles=candles, funding=tuple(replace(event, rate=Decimal(0)) for event in sample.funding)
    )
    trial = evaluate_trial(sample, "alvarez_rsi5_hourly", sz_decimals=3)
    assert trial.base.return_pct == trial.stress.return_pct == trial.delay.return_pct == 0
    assert len(trial.blocks) == 5
    assert trial.controls["short"] is None
    assert "insolvent" in trial.control_errors["short"]
    assert set(trial.control_errors) == {"short"}
    assert trial.passes is False
    assert any("Full-period return" in reason for reason in trial.reasons)


def test_insolvent_long_control_does_not_hide_candidate_gate_reasons() -> None:
    sample = dataset(1000)
    sample = replace(
        sample,
        candles=tuple(
            replace(bar, open=Decimal(100), high=Decimal(100), low=Decimal(100), close=Decimal(100))
            for bar in sample.candles
        ),
        funding=tuple(replace(event, rate=Decimal("0.04")) for event in sample.funding),
    )
    trial = evaluate_trial(sample, "alvarez_rsi5_hourly", sz_decimals=3)
    assert trial.base.trades == 0
    assert trial.controls["long"] is None
    assert set(trial.control_errors) == {"long"}
    assert any("30 full-period" in reason for reason in trial.reasons)


def test_control_reporting_revision_is_explicit_in_declaration(tmp_path: Path) -> None:
    output = tmp_path / "replication"
    run_replication(tmp_path, output)
    declaration = json.loads((output / "declaration.json").read_text())
    assert declaration["schema_version"] == 3
    assert declaration["control_failure_policy"] == "null_statistics_and_explicit_error_preserve_candidate_results"
