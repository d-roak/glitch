"""Regression coverage for malformed market isolation in archived replication."""

import json
from dataclasses import replace
from importlib import import_module
from pathlib import Path
from tempfile import TemporaryDirectory

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"


@settings(derandomize=True, database=None, max_examples=16, deadline=None)
@given(malformed=st.one_of(st.none(), st.integers(), st.text(max_size=20), st.lists(st.integers(), max_size=3)))
def test_malformed_market_does_not_discard_other_replication_trials(
    malformed: int | str | list[int] | None,
) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        data = import_module("quant.data")
        replication = import_module("quant.replication")
        fixtures = import_module("quant.experiment_test")

    with TemporaryDirectory() as directory:
        root = Path(directory)
        bad_file = next(trial.dataset_file for trial in replication.TRIALS if trial.coin == "BTC")
        good_file = next(trial.dataset_file for trial in replication.TRIALS if trial.coin == "ETH")
        bad_path = root / bad_file
        good_path = root / good_file
        bad_path.parent.mkdir(parents=True)
        good_path.parent.mkdir(parents=True, exist_ok=True)
        bad_path.write_text(json.dumps(malformed), encoding="utf-8")
        data.save_dataset(replace(fixtures.dataset(1_000), coin="ETH"), good_path)

        output = root / "replication"
        summary = replication.run_replication(root, output)
        bad_trials = [trial for trial in replication.TRIALS if trial.dataset_file == bad_file]
        good_trials = [trial for trial in replication.TRIALS if trial.dataset_file == good_file]
        assert summary["intended_trials"] == len(replication.TRIALS)
        assert summary["completed_trials"] == len(good_trials)
        for trial in bad_trials:
            result = json.loads((output / f"{trial.coin}-{trial.candidate}.json").read_text(encoding="utf-8"))
            assert result["status"] == "untestable"
