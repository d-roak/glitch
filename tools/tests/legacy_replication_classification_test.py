"""Property coverage for classification in the archived replication runner."""

import json
from dataclasses import replace
from decimal import Decimal
from importlib import import_module
from pathlib import Path
from tempfile import TemporaryDirectory

import pytest
from hypothesis import example, given, settings
from hypothesis import strategies as st

LEGACY_ROOT = Path(__file__).resolve().parents[2] / "legacy"
BASELINE = "reversal_15m"


@settings(derandomize=True, database=None, max_examples=8, deadline=None)
@given(move_cents=st.integers(25, 35), run_length=st.integers(6, 9), passing_coin=st.sampled_from(("BTC", "ETH")))
@example(move_cents=25, run_length=6, passing_coin="BTC")
def test_baseline_classification_is_independent_of_numerical_gate(
    move_cents: int, run_length: int, passing_coin: str
) -> None:
    with pytest.MonkeyPatch.context() as patch:
        patch.syspath_prepend(str(LEGACY_ROOT))
        data = import_module("quant.data")
        replication = import_module("quant.replication")
        fixtures = import_module("quant.replication_test")

    with TemporaryDirectory() as directory:
        root = Path(directory)
        baseline_trials = [trial for trial in replication.TRIALS if trial.candidate == BASELINE]
        sample = fixtures.intraday_sample(12)
        amplitude = Decimal(move_cents).scaleb(-2)
        metadata = []
        for trial in baseline_trials:
            if trial.coin not in {"BTC", "ETH", "SOL"}:
                continue
            opened = Decimal(100)
            candles = []
            for index, bar in enumerate(sample.candles):
                interval, component = divmod(index, 3)
                run, offset = divmod(interval, run_length)
                direction = 1 if run % 2 == 0 else -1
                # Move against the previous two candle bodies where they agree, so both execution lags
                # can gain after costs. Every eighth run moves against the position to produce losses.
                if trial.coin == passing_coin and component == 0 and offset >= 2:
                    opened += amplitude * direction * (1 if run % 8 == 3 else -1)
                closed = opened + Decimal(direction).scaleb(-1) if component == 2 else opened
                candles.append(
                    replace(bar, open=opened, close=closed, high=max(opened, closed), low=min(opened, closed))
                )
            path = root / trial.dataset_file
            path.parent.mkdir(parents=True, exist_ok=True)
            data.save_dataset(
                replace(
                    sample,
                    coin=trial.coin,
                    candles=tuple(candles),
                    funding=tuple(replace(event, rate=Decimal(0)) for event in sample.funding),
                ),
                path,
            )
            # SOL has candles but no verified precision. The other declared markets have no candles.
            if trial.coin != "SOL":
                metadata.append({"name": trial.coin, "szDecimals": trial.sz_decimals})
        (root / "reports/pairs-001/native-metadata.json").write_text(
            json.dumps({"collateralToken": 0, "universe": metadata}), encoding="utf-8"
        )

        output = root / "replication"
        summary = replication.run_replication(root, output)
        failed_coin = "ETH" if passing_coin == "BTC" else "BTC"
        passing = json.loads((output / f"{passing_coin}-{BASELINE}.json").read_text(encoding="utf-8"))
        failing = json.loads((output / f"{failed_coin}-{BASELINE}.json").read_text(encoding="utf-8"))
        assert passing["passes"] is True and passing["reasons"] == []
        assert failing["passes"] is False
        assert "Full-period return not positive in both cost cases" in failing["reasons"]
        assert "One-bar-delayed full-period net return is not positive" in failing["reasons"]
        assert passing["status"] == "exploratory_only"
        assert failing["status"] == "exploratory_only"
        assert passing["live_eligible"] is failing["live_eligible"] is False

        assert summary["historical_leads"] == []
        assert summary["live_eligible"] is False
        assert summary["intended_trials"] == len(replication.TRIALS)
        assert summary["completed_trials"] == 2
        assert summary["breadth"][BASELINE] == {
            "intended_markets": len(baseline_trials),
            "completed_markets": 2,
            "historical_lead_markets": [],
            "classification": "exploratory_only",
        }
        statuses = {row["coin"]: row["status"] for row in summary["trials"] if row["candidate"] == BASELINE}
        assert statuses == {
            trial.coin: {"BTC": "exploratory_only", "ETH": "exploratory_only", "SOL": "untestable"}.get(
                trial.coin, "unavailable"
            )
            for trial in baseline_trials
        }
