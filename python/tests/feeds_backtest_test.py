import json
from decimal import Decimal
from pathlib import Path
from typing import Any

import pytest
from glitch.engine import replay_hourly
from glitch.sandbox import HOUR_MS, SandboxError
from glitch.sandbox._feeds import _load, _metrics


@pytest.fixture
def archive(tmp_path: Path) -> tuple[Path, dict[str, Any]]:
    def row(t: int) -> dict[str, Any]:
        return {"start_ms": t, "end_ms": t + HOUR_MS, "open": "100", "high": "101", "low": "99", "close": "100"}

    path = tmp_path / "hourly.json"
    path.write_text(
        json.dumps(
            {
                "schema_version": 1,
                "mock": True,
                "network": "mock",
                "source": "glitch-feeds/mock-backtest-v1",
                "coin": "BTC",
                "interval": "1h",
                "candles": [row(t) for t in range(0, 4 * HOUR_MS, HOUR_MS)],
                "funding": [{"time_ms": t, "rate": "0"} for t in range(0, 4 * HOUR_MS, HOUR_MS)],
            }
        )
    )
    return path, {"path": path.name, "instrument": "BTC", "mock": True}


def test_filter_and_present_native_replay(archive: tuple[Path, dict[str, Any]]) -> None:
    path, selection = archive
    bars, funding = _load(path.parent, selection, HOUR_MS, 4 * HOUR_MS)
    replay = replay_hourly(
        bars,
        funding,
        [1, 1, 1],
        initial_cash="100",
        exposure="0.25",
        min_notional="10",
        size_decimals=2,
        fee_bps="10",
        slippage_bps="0",
        credit_funding=True,
        statistics=True,
    )
    result = _metrics(bars, json.loads(replay))
    assert result["equity"][0] == {"t": HOUR_MS, "v": 100}
    assert result["equity"][-1] == {"t": 4 * HOUR_MS, "v": 99.952}
    assert result["drawdown"][-1] == {"t": 4 * HOUR_MS, "v": -0.00048}
    assert result["summary"]["net_return"] == -0.00048
    assert result["summary"]["max_drawdown"] == -0.00048
    assert result["summary"]["trades"] == 1
    assert result["closed_pnl"] == [-0.048]
    assert result["fills"][0]["time_ms"] == 2 * HOUR_MS
    assert Decimal(result["fills"][0]["fee"]) == Decimal("0.024")
    assert result["fills"][1]["reduce_only"] is True


def test_reject_gap_and_outside_path(archive: tuple[Path, dict[str, Any]]) -> None:
    path, selection = archive
    dataset = json.loads(path.read_bytes())
    dataset["funding"].pop()
    path.write_text(json.dumps(dataset))
    with pytest.raises(SandboxError, match="one funding observation"):
        _load(path.parent, selection, 0, 4 * HOUR_MS)
    dataset["candles"].pop(1)
    path.write_text(json.dumps(dataset))
    with pytest.raises(SandboxError, match="gap"):
        _load(path.parent, selection, 0, 4 * HOUR_MS)
    outside = path.parent.parent / "outside.json"
    outside.write_bytes(path.read_bytes())
    (path.parent / "escape").symlink_to(outside)
    with pytest.raises(SandboxError, match="inside the archive root"):
        _load(path.parent, selection | {"path": "escape"}, 0, 4 * HOUR_MS)


def test_reject_copied_mock_archive_in_real_mode(archive: tuple[Path, dict[str, Any]]) -> None:
    path, selection = archive
    with pytest.raises(SandboxError, match="mock marker"):
        _load(path.parent, selection | {"mock": False}, 0, 4 * HOUR_MS)
    dataset = json.loads(path.read_bytes())
    del dataset["mock"]
    path.write_text(json.dumps(dataset))
    with pytest.raises(SandboxError, match="mock marker"):
        _load(path.parent, selection, 0, 4 * HOUR_MS)
