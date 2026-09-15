from __future__ import annotations

import json
from pathlib import Path

import pytest

from quant import screen


def test_resume_keeps_original_window_after_data_error(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    requests: list[dict[str, object]] = []

    def unavailable(**kwargs: object) -> None:
        requests.append(kwargs)
        raise ValueError("Incomplete candle coverage")

    monkeypatch.setattr(screen, "RWA_MARKETS", ("xyz:SP500",))
    monkeypatch.setattr(
        screen, "_post", lambda *args: {"collateralToken": 0, "universe": [{"name": "xyz:SP500", "szDecimals": 3}]}
    )
    monkeypatch.setattr(screen, "fetch_dataset", unavailable)
    output = tmp_path / "run"
    first = screen.screen_rwa(output, hours=500)
    second = screen.screen_rwa(output, hours=500, resume=True)
    assert first == second
    assert requests[0] == requests[1]


def test_refuses_to_overwrite_a_run(tmp_path: Path) -> None:
    with pytest.raises(FileExistsError):
        screen.screen_rwa(tmp_path)


def test_resume_rejects_changed_candidates(tmp_path: Path) -> None:
    (tmp_path / "declaration.json").write_text(
        json.dumps(
            {
                "network": "mainnet",
                "coins": list(screen.RWA_MARKETS),
                "start_ms": 0,
                "end_ms": 4800 * 3600000,
                "candidates": ["changed"],
                "fee_bps_per_fill": "9",
                "exposure_fraction": "0.25",
                "initial_usdc_per_independent_experiment": "100",
            }
        )
    )
    with pytest.raises(ValueError, match="declaration"):
        screen.screen_rwa(tmp_path, resume=True)
