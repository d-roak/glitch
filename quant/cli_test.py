from __future__ import annotations

import pytest

from quant.cli import _milliseconds, parser


def test_milliseconds_rejects_invalid_values() -> None:
    with pytest.raises(Exception, match="milliseconds"):
        _milliseconds("-1")


def test_fetch_dataset_requires_all_data_arguments() -> None:
    with pytest.raises(SystemExit):
        parser().parse_args(["fetch-dataset"])
