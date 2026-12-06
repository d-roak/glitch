from __future__ import annotations

import json
from pathlib import Path

import pytest

from quant.cli import _milliseconds, main, parser


def test_capture_ticks_has_finite_default_and_no_wallet_options(tmp_path: Path) -> None:
    args = parser().parse_args(["capture-ticks", "--output", str(tmp_path / "ticks")])
    assert args.seconds == 3600
    assert args.output == tmp_path / "ticks"
    with pytest.raises(SystemExit):
        parser().parse_args(["capture-ticks", "--output", str(tmp_path), "--config", "private.json"])
    with pytest.raises(ValueError, match="seconds"):
        main(["capture-ticks", "--output", str(tmp_path / "ticks"), "--seconds", "0"])
    assert not (tmp_path / "ticks").exists()


def test_summarize_ticks_requires_capture_and_fresh_output(tmp_path: Path) -> None:
    args = parser().parse_args(
        ["summarize-ticks", "--capture", str(tmp_path), "--output", str(tmp_path / "quality.json")]
    )
    assert args.capture == tmp_path
    existing = tmp_path / "keep.json"
    existing.write_text("keep")
    with pytest.raises(ValueError, match="new"):
        main(["summarize-ticks", "--capture", str(tmp_path), "--output", str(existing)])
    assert existing.read_text() == "keep"
    with pytest.raises(ValueError, match="finalized"):
        main(["summarize-ticks", "--capture", str(tmp_path), "--output", str(tmp_path / "quality.json")])
    assert not (tmp_path / "quality.json").exists()


def test_research_ticks_has_no_tuning_options_and_requires_new_output(tmp_path: Path) -> None:
    args = parser().parse_args(["research-ticks", "--capture", str(tmp_path), "--output", str(tmp_path / "probe.json")])
    assert args.capture == tmp_path
    with pytest.raises(SystemExit):
        parser().parse_args(
            [
                "research-ticks",
                "--capture",
                str(tmp_path),
                "--output",
                str(tmp_path / "probe.json"),
                "--threshold",
                "0.1",
            ]
        )
    existing = tmp_path / "keep.json"
    existing.write_text("keep")
    with pytest.raises(ValueError, match="new"):
        main(["research-ticks", "--capture", str(tmp_path), "--output", str(existing)])
    assert existing.read_text() == "keep"
    with pytest.raises(ValueError, match="finalized"):
        main(["research-ticks", "--capture", str(tmp_path), "--output", str(tmp_path / "probe.json")])
    assert not (tmp_path / "probe.json").exists()


def test_research_ibs_has_fixed_basket_and_requires_output() -> None:
    with pytest.raises(SystemExit):
        parser().parse_args(["research-ibs"])
    args = parser().parse_args(["research-ibs", "--output", "reports/ibs", "--replay"])
    assert args.output == Path("reports/ibs") and args.data_root == Path(".") and args.replay is True
    with pytest.raises(SystemExit):
        parser().parse_args(["research-ibs", "--output", "reports/ibs", "--coin", "BTC"])


def test_research_ibs_missing_cache_retains_failure_and_replays(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setattr("quant.data.urlopen", lambda *args, **kwargs: pytest.fail("IBS contacted exchange"))
    output = tmp_path / "ibs"
    args = ["research-ibs", "--data-root", str(tmp_path), "--output", str(output)]
    assert main(args) == 2
    summary = json.loads(capsys.readouterr().out)
    assert summary["complete"] is False and summary["status"] == "untestable"
    assert summary["live_eligible"] is False
    assert main([*args, "--replay"]) == 2
    assert json.loads(capsys.readouterr().out) == summary


def test_research_unit_carry_requires_output_and_has_fixed_market_selection() -> None:
    with pytest.raises(SystemExit):
        parser().parse_args(["research-unit-carry"])
    arguments = parser().parse_args(["research-unit-carry", "--output", "reports/unit-carry", "--replay"])
    assert arguments.output == Path("reports/unit-carry")
    assert arguments.data_root == Path(".") and arguments.replay is True
    for option, value in (("--coin", "SOL"), ("--days", "1"), ("--fee-bps", "0")):
        with pytest.raises(SystemExit):
            parser().parse_args(["research-unit-carry", "--output", "reports/unit-carry", option, value])


def test_research_unit_carry_replay_requires_existing_artifacts(tmp_path: Path) -> None:
    output = tmp_path / "absent"
    with pytest.raises(ValueError, match="Replay|replay"):
        main(["research-unit-carry", "--data-root", str(tmp_path), "--output", str(output), "--replay"])
    assert not output.exists()


def test_research_unit_carry_sol_only_declares_single_market(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    output = tmp_path / "sol"
    arguments = ["research-unit-carry", "--data-root", str(tmp_path), "--output", str(output), "--sol-only"]
    assert main(arguments) == 2
    summary = json.loads(capsys.readouterr().out)
    assert [row["coin"] for row in summary["trials"]] == ["SOL"]
    assert summary["request_attempts"] == 0 and summary["live_eligible"] is False
    assert main([*arguments, "--replay"]) == 2
    assert json.loads(capsys.readouterr().out) == summary


def test_research_unit_carry_missing_cache_reports_both_trials_without_network(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    def deny_network(*args: object, **kwargs: object) -> None:
        raise AssertionError("Missing cached inputs must not trigger exchange requests")

    monkeypatch.setattr("quant.data.urlopen", deny_network)
    output = tmp_path / "unit-carry"
    assert main(["research-unit-carry", "--data-root", str(tmp_path), "--output", str(output)]) == 2
    summary = json.loads(capsys.readouterr().out)
    assert summary["complete"] is False
    assert {trial["coin"] for trial in summary["trials"]} == {"BTC", "ETH"}
    assert summary["request_attempts"] == 0
    assert summary["live_eligible"] is False
    assert main(["research-unit-carry", "--data-root", str(tmp_path), "--output", str(output), "--replay"]) == 2
    assert json.loads(capsys.readouterr().out) == summary


def test_research_carry_requires_output_and_exposes_no_tuning_options() -> None:
    with pytest.raises(SystemExit):
        parser().parse_args(["research-carry"])
    arguments = parser().parse_args(["research-carry", "--output", "reports/carry", "--replay"])
    assert arguments.output == Path("reports/carry") and arguments.replay is True
    with pytest.raises(SystemExit):
        parser().parse_args(["research-carry", "--output", "reports/carry", "--days", "1"])


def test_research_carry_missing_replay_creates_nothing(tmp_path: Path) -> None:
    output = tmp_path / "absent"
    with pytest.raises(ValueError, match="Replay"):
        main(["research-carry", "--output", str(output), "--replay"])
    assert not output.exists()


def test_milliseconds_rejects_invalid_values() -> None:
    with pytest.raises(Exception, match="milliseconds"):
        _milliseconds("-1")


def test_fetch_dataset_requires_all_data_arguments() -> None:
    with pytest.raises(SystemExit):
        parser().parse_args(["fetch-dataset"])


def test_observe_requires_output_and_rejects_unknown_network() -> None:
    with pytest.raises(SystemExit):
        parser().parse_args(["observe"])
    with pytest.raises(SystemExit):
        parser().parse_args(["observe", "--output", "reports/observations", "--network", "other"])
    arguments = parser().parse_args(["observe", "--output", "reports/observations"])
    assert arguments.network == "mainnet"


def test_observe_series_requires_explicit_count() -> None:
    with pytest.raises(SystemExit):
        parser().parse_args(["observe-series", "--output", "reports/study"])
    arguments = parser().parse_args(["observe-series", "--output", "reports/study", "--samples", "2"])
    assert arguments.samples == 2 and arguments.network == "mainnet"


def test_evaluate_forward_requires_study_and_output() -> None:
    with pytest.raises(SystemExit):
        parser().parse_args(["evaluate-forward", "--study", "reports/study"])
    arguments = parser().parse_args(
        ["evaluate-forward", "--study", "reports/study", "--output", "reports/evaluation.json"]
    )
    assert str(arguments.study) == "reports/study"


def test_evaluate_forward_never_overwrites_output(tmp_path: Path) -> None:
    output = tmp_path / "existing.json"
    output.write_text("preserved")
    with pytest.raises(ValueError, match="new file"):
        main(["evaluate-forward", "--study", str(tmp_path / "absent"), "--output", str(output)])
    assert output.read_text() == "preserved"


def test_observe_series_invalid_count_never_creates_study(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="samples"):
        main(["observe-series", "--output", str(tmp_path / "absent"), "--samples", "0"])
    assert not (tmp_path / "absent").exists()


def test_research_pairs_requires_output_and_defaults_to_bounded_window() -> None:
    with pytest.raises(SystemExit):
        parser().parse_args(["research-pairs"])
    arguments = parser().parse_args(["research-pairs", "--output", "reports/pairs", "--replay"])
    assert arguments.hours == 336 and arguments.replay is True


def test_research_pairs_invalid_window_creates_nothing(tmp_path: Path) -> None:
    output = tmp_path / "absent"
    with pytest.raises(ValueError, match="hours"):
        main(["research-pairs", "--output", str(output), "--hours", "100000"])
    assert not output.exists()


def test_research_replication_requires_output_and_has_no_download_options() -> None:
    with pytest.raises(SystemExit):
        parser().parse_args(["research-replication"])
    arguments = parser().parse_args(["research-replication", "--output", "reports/replication", "--replay"])
    assert arguments.replay is True and arguments.data_root == Path(".")
    with pytest.raises(SystemExit):
        parser().parse_args(["research-replication", "--output", "reports/replication", "--network", "mainnet"])


def test_research_replication_cli_creates_missing_data_ledger(tmp_path: Path) -> None:
    assert main(["research-replication", "--data-root", str(tmp_path), "--output", str(tmp_path / "report")]) == 0
    assert (tmp_path / "report" / "ledger.md").is_file()
