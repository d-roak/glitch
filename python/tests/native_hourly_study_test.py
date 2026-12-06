import json
import subprocess
import sys
from decimal import Decimal
from pathlib import Path

from glitch.engine import replay_hourly

from python.tests.batch_techniques_test import synthetic_dataset
from quant.data import save_dataset

PLAN = Path("docs/lab/native-hourly.toml")
COMMAND = [sys.executable, "-m", "tools.native_hourly_study"]


def test_native_hourly_study(tmp_path: Path) -> None:
    cache = tmp_path / "cache"
    (cache / "datasets").mkdir(parents=True)
    save_dataset(synthetic_dataset("BTC"), cache / "datasets/btc-initial-4800h.json")
    output = tmp_path / "study"
    run = subprocess.run([*COMMAND, str(PLAN), str(cache), str(output)], capture_output=True, text=True)
    assert run.returncode == 0, run.stderr
    summary = json.loads(run.stdout)
    assert summary["live_eligible"] is False
    assert summary["completed"] == 2
    assert summary["unavailable"] == 20
    record = json.loads((output / "BTC-breakout_24_12.json").read_text())
    assert record["engine_id"] == "hourly-paper-v1"
    assert record["causality"]["failure"] is None
    blocks = record["blocks"]
    assert [(block["start_ms"], block["end_ms"]) for block in blocks] == [
        (i * 720_000_000, (i + 1) * 720_000_000) for i in range(5)
    ]
    assert len(record["reasons"]) > 0
    for period in [record["full"], *blocks]:
        for case in ("base", "stress"):
            assert period[case]["trades"] == period["legacy"][case]["trades"] > 0
            assert abs(Decimal(period[case]["return_delta_pct_points"])) < Decimal("0.000000000001")
        assert Decimal(period["stress"]["fees_usdc"]) > Decimal(period["base"]["fees_usdc"]) > 0
        assert Decimal(period["stress"]["funding_paid_usdc"]) > Decimal(period["base"]["funding_paid_usdc"])
    report = subprocess.run(
        ["glitch-lab", "report", str(output / "comparison.json"), "--format", "markdown"],
        capture_output=True,
        text=True,
        check=True,
    )
    assert "Unavailable" in report.stdout
    assert "BTC / breakout&#95;24&#95;12" in report.stdout


def test_native_study_rejects_modified_plan(tmp_path: Path) -> None:
    plan = tmp_path / "plan.toml"
    plan.write_text(PLAN.read_text().replace('["base", "stress"]', '["base"]'))
    output = tmp_path / "study"
    run = subprocess.run([*COMMAND, str(plan), str(tmp_path), str(output)], capture_output=True, text=True)
    assert run.returncode == 2
    assert "declaration" in run.stderr
    assert not output.exists()


def test_native_trade_statistics_include_funding_at_reversal() -> None:
    hour = 3_600_000
    bars = [(i * hour, "100", "100", "100", "100") for i in range(6)]
    result = json.loads(
        replay_hourly(
            bars,
            [(2 * hour, "0.04"), (3 * hour, "0.04")],
            [1, -1, -1, 0, 0, 0],
            initial_cash="100",
            exposure="0.25",
            min_notional="10",
            size_decimals=2,
            fee_bps="0",
            slippage_bps="0",
            credit_funding=True,
            statistics=True,
        )
    )
    assert {key: Decimal(value) for key, value in result["statistics"].items()} == {
        "trades": 2,
        "return_pct": Decimal("-0.04"),
        "drawdown_pct": Decimal("-1"),
        "profit_factor": Decimal("0.96"),
        "fees_usdc": Decimal("0"),
        "funding_paid_usdc": Decimal("0.04"),
        "skipped_entries": 0,
    }
