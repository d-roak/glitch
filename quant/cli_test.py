from __future__ import annotations

import pytest

from quant.cli import _milliseconds, parser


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
