from __future__ import annotations

from pathlib import Path

import pytest

from quant.cli import _milliseconds, main, parser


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
