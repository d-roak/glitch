from __future__ import annotations

import io
import json
from copy import deepcopy
from pathlib import Path
from typing import cast
from urllib.request import Request

import pytest

from quant.cli import main
from quant.whale_data import collect_accounts, fetch_leaderboard
from quant.whale_study import summarize_portfolio, write_study


def portfolio() -> list[object]:
    return [
        [
            "month",
            {
                "accountValueHistory": [[0, "100"], [86_400_000, "1010"]],
                "pnlHistory": [[0, "0"], [43_200_000, "20"], [86_400_000, "10"]],
                "vlm": "2000",
            },
        ]
    ]


def test_portfolio_does_not_mistake_deposits_for_profit() -> None:
    report = summarize_portfolio(portfolio())
    assert report["month"] == {
        "exchange_pnl_change": "10",
        "sampled_pnl_drawdown_usd": "10",
        "pnl_points": 3,
        "start_ms": 0,
        "end_ms": 86_400_000,
        "account_value_first": "100",
        "account_value_last": "1010",
        "account_value_start_ms": 0,
        "account_value_end_ms": 86_400_000,
        "reported_volume": "2000",
        "cashflow_adjusted_return": None,
    }


def test_portfolio_rejects_points_after_response_receipt() -> None:
    with pytest.raises(ValueError, match="receipt"):
        summarize_portfolio(portfolio(), received_ms=86_399_999)
    assert summarize_portfolio(portfolio(), received_ms=86_400_000)


def test_portfolio_subtraction_preserves_supported_decimal_precision() -> None:
    value = "9999999999999999999999999.999"
    report = summarize_portfolio(
        [
            [
                "month",
                {
                    "pnlHistory": [[0, "-" + value], [1, value], [2, "-" + value]],
                    "accountValueHistory": [[0, "1"], [2, "1"]],
                    "vlm": "0",
                },
            ]
        ]
    )
    month = cast(dict[str, object], report["month"])
    assert month["sampled_pnl_drawdown_usd"] == "19999999999999999999999999.998"


@pytest.mark.parametrize("case", ["unknown", "duplicate", "backward", "nonfinite", "float", "empty"])
def test_portfolio_rejects_ambiguous_series(case: str) -> None:
    rows = deepcopy(portfolio())
    if case == "duplicate":
        rows += deepcopy(rows)
    else:
        row = rows[0]
        assert isinstance(row, list) and isinstance(row[1], dict)
        values = row[1]
        if case == "unknown":
            values["unexpected"] = 1
        elif case == "backward":
            values["pnlHistory"] = [[1, "0"], [0, "1"]]
        elif case == "nonfinite":
            values["pnlHistory"] = [[0, "NaN"]]
        elif case == "float":
            values["vlm"] = 1.0
        else:
            values["pnlHistory"] = []
    with pytest.raises(ValueError):
        summarize_portfolio(rows)


def test_report_refuses_existing_output_before_loading_capture(tmp_path: Path) -> None:
    output = tmp_path / "keep.json"
    output.write_text("keep")
    with pytest.raises(ValueError, match="new"):
        write_study(tmp_path / "absent", output)
    assert output.read_text() == "keep"


def test_report_missing_capture_creates_nothing(tmp_path: Path) -> None:
    output = tmp_path / "report.json"
    with pytest.raises(ValueError, match="regular"):
        write_study(tmp_path / "absent", output)
    assert not output.exists()


def test_archived_study_runs_offline_and_missing_is_not_zero(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    class Response(io.BytesIO):
        status = 200

    def request(req: Request, *, timeout: int) -> Response:
        value: object
        if req.method == "GET":
            value = {
                "leaderboardRows": [
                    {
                        "ethAddress": "0x" + "1" * 40,
                        "accountValue": "1000000",
                        "windowPerformances": [["month", {"pnl": "100", "roi": "0.001", "vlm": "0"}]],
                    }
                ]
            }
        else:
            kind = json.loads(cast(bytes, req.data))["type"]
            value = portfolio() if kind == "portfolio" else {} if kind == "clearinghouseState" else []
        return Response(json.dumps(value).encode())

    monkeypatch.setattr("quant.whale_data.urlopen", request)
    monkeypatch.setattr("quant.public_http._state_path", lambda: tmp_path / "pace.json")
    clock = iter(range(1_000_000, 2_000_000, 61))
    monkeypatch.setattr("quant.public_http.time.time", lambda: next(clock))
    capture = tmp_path / "capture"
    fetch_leaderboard(capture)
    partial = write_study(capture, tmp_path / "partial.json")
    accounts = cast(list[dict[str, object]], partial["accounts"])
    assert accounts[0]["activity"] is None and accounts[0]["errors"]
    assert partial["analysis_complete"] is False
    collect_accounts(capture)
    monkeypatch.setattr("quant.whale_data.urlopen", lambda *a, **kw: pytest.fail("Offline study made request"))
    output = tmp_path / "report.json"
    assert main(["research-whales", "--capture", str(capture), "--output", str(output)]) == 0
    report = json.loads(capsys.readouterr().out)
    assert report == json.loads(output.read_text())
    assert report["live_eligible"] is False and report["capture_status"] == "complete"
    assert report["analysis_complete"] is True
    assert report["accounts"][0]["errors"] == []
    assert report["accounts"][0]["portfolio"]["month"]["exchange_pnl_change"] == "10"
    manifest_path = capture / "manifest.json"
    manifest = json.loads(manifest_path.read_text())
    next(row for row in manifest["files"] if row["kind"] == "portfolio")["received_ms"] = None
    manifest_path.write_text(json.dumps(manifest))
    rejected = write_study(capture, tmp_path / "missing-receipt.json")
    assert rejected["analysis_complete"] is False
    rejected_accounts = cast(list[dict[str, object]], rejected["accounts"])
    assert rejected_accounts[0]["portfolio"] is None
    assert "receipt" in str(rejected_accounts[0]["errors"])
