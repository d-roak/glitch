import json
import subprocess
from decimal import Decimal
from pathlib import Path

import pytest

from python.tests.batch_techniques_test import synthetic_dataset
from quant.batch import run_batch
from quant.data import save_dataset

PLAN = Path("docs/lab/worked-example.toml")


def test_worked_example_command(tmp_path: Path) -> None:
    cache = tmp_path / "cache"
    (cache / "datasets").mkdir(parents=True)
    (cache / "reports/rwa-initial").mkdir(parents=True)
    save_dataset(synthetic_dataset("BTC"), cache / "datasets/btc-initial-4800h.json")
    save_dataset(synthetic_dataset("xyz:GOLD"), cache / "reports/rwa-initial/xyz-GOLD-dataset.json")
    output = tmp_path / "study"
    command = ["glitch-lab", "batch-parity", str(PLAN), str(cache), str(output)]
    run = subprocess.run(command, capture_output=True, text=True)
    assert run.returncode == 0, run.stderr
    result = json.loads(run.stdout)
    assert result["compared_trials"] == 4
    assert result["unavailable_trials"] == 18
    assert result["live_eligible"] is False
    assert len(result["causality"]) == 4
    assert all(len(check["positions"]) == 64 and check["failure"] is None for check in result["causality"])
    legacy_batch = tmp_path / "legacy-batch"
    run_batch(cache, legacy_batch)
    trials = list((output / "legacy").glob("*.json"))
    assert len(trials) == 4
    for trial in trials:
        expected = (legacy_batch / trial.name).read_bytes()
        assert trial.read_bytes() == expected
        assert (output / "lab" / trial.name).read_bytes() == expected
        record = json.loads(trial.read_bytes())
        assert len(record["blocks"]) == 5
        for period in [record, *record["blocks"]]:
            assert period["base"]["trades"] > 0
            assert Decimal(period["stress"]["fees_usdc"]) > Decimal(period["base"]["fees_usdc"])
            assert Decimal(period["stress"]["funding_paid_usdc"]) > Decimal(period["base"]["funding_paid_usdc"])
    report = subprocess.run(
        ["glitch-lab", "report", str(output / "comparison.json"), "--format", "markdown"],
        capture_output=True,
        text=True,
        check=True,
    )
    assert "Unavailable" in report.stdout
    assert "BTC / breakout&#95;24&#95;12" in report.stdout
    retry = subprocess.run(command, capture_output=True, text=True)
    assert retry.returncode == 2


def test_empty_cache_fails_but_retains_unavailable_trials(tmp_path: Path) -> None:
    output = tmp_path / "study"
    run = subprocess.run(
        ["glitch-lab", "batch-parity", str(PLAN), str(tmp_path), str(output)],
        capture_output=True,
        text=True,
    )
    assert run.returncode == 2
    assert "No cached markets" in run.stderr
    summary = json.loads((output / "summary.json").read_bytes())
    assert summary["unavailable_trials"] == 22
    assert summary["compared_trials"] == 0


@pytest.mark.parametrize("changes", ["declared_trials = 21", 'splitter = "random"'])
def test_nonmatching_plan_rejected(tmp_path: Path, changes: str) -> None:
    key = changes.split(" = ")[0]
    plan = tmp_path / "plan.toml"
    content = PLAN.read_text()
    plan.write_text("\n".join(changes if line.startswith(f"{key} = ") else line for line in content.splitlines()))
    output = tmp_path / "study"
    run = subprocess.run(
        ["glitch-lab", "batch-parity", str(plan), str(tmp_path), str(output)],
        capture_output=True,
        text=True,
    )
    assert run.returncode == 2
    assert "declaration" in run.stderr
    assert not output.exists()


def test_mislabeled_cached_market_rejected(tmp_path: Path) -> None:
    cache = tmp_path / "cache"
    (cache / "datasets").mkdir(parents=True)
    save_dataset(synthetic_dataset("ETH"), cache / "datasets/btc-initial-4800h.json")
    run = subprocess.run(
        ["glitch-lab", "batch-parity", str(PLAN), str(cache), str(tmp_path / "study")],
        capture_output=True,
        text=True,
    )
    assert run.returncode == 2
    assert "Dataset market/network differs from declared input" in run.stderr
