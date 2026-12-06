from __future__ import annotations

import io
import json
from email.message import Message
from pathlib import Path
from typing import cast
from urllib.error import HTTPError
from urllib.request import Request

import pytest

from quant.whale_data import collect_accounts, fetch_leaderboard, load_capture, select_cohort


def row(index: int, pnl: str, volume: str = "1000", all_time: str = "100") -> dict[str, object]:
    return {
        "ethAddress": "0x" + f"{index:040x}",
        "accountValue": "1000000",
        "displayName": None,
        "windowPerformances": [
            ["month", {"pnl": pnl, "roi": "0.01", "vlm": volume}],
            ["allTime", {"pnl": all_time, "roi": "0.1", "vlm": "100000"}],
        ],
    }


def leaderboard() -> dict[str, object]:
    return {
        "leaderboardRows": [
            row(1, "10"),
            row(2, "30"),
            row(3, "20"),
            row(4, "-50", "50000"),
            row(5, "99", all_time="-1"),
        ]
    }


def test_rejects_unknown_leaderboard_schema() -> None:
    with pytest.raises(ValueError, match="fields"):
        select_cohort({"leaderboardRows": [], "secret": "not accepted"})


def test_cohort_is_monthly_pnl_not_roi_and_has_comparison() -> None:
    selected = select_cohort(leaderboard())
    assert [item["address"] for item in selected] == ["0x" + f"{i:040x}" for i in (2, 3, 1, 4)]
    assert selected[-1]["role"] == "comparison"


@pytest.mark.parametrize("mutation", ["duplicate", "NaN", "address", "unknown_window"])
def test_selection_rejects_ambiguous_inputs(mutation: str) -> None:
    data = row(1, "10")
    if mutation == "NaN":
        data["accountValue"] = "NaN"
    elif mutation == "address":
        data["ethAddress"] = "private-key"
    elif mutation == "unknown_window":
        data["windowPerformances"] = [["future", {"pnl": "1", "roi": "1", "vlm": "1"}]]
    with pytest.raises(ValueError):
        select_cohort({"leaderboardRows": [data, data] if mutation == "duplicate" else [data]})


class Response(io.BytesIO):
    status = 200


def network(monkeypatch: pytest.MonkeyPatch, output: Path, *, fail_at: int = 0) -> list[Request]:
    requests: list[Request] = []
    monkeypatch.setattr("quant.public_http._state_path", lambda: output.parent / "pace.json")
    clock = iter(range(1_000_000, 2_000_000, 61))
    monkeypatch.setattr("quant.public_http.time.time", lambda: next(clock))

    def open_request(request: Request, *, timeout: int) -> Response:
        requests.append(request)
        if fail_at and len(requests) == fail_at:
            raise OSError("network unavailable")
        if request.method == "GET":
            result: object = leaderboard()
        else:
            assert (output / "selection.json").is_file()
            payload = json.loads(cast(bytes, request.data))
            result = {} if payload["type"] == "clearinghouseState" else []
        return Response(json.dumps(result).encode())

    monkeypatch.setattr("quant.whale_data.urlopen", open_request)
    return requests


def test_collect_is_bounded_and_replay_has_no_network(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    output = tmp_path / "capture"
    requests = network(monkeypatch, output)
    assert fetch_leaderboard(output)["status"] == "leaderboard_ready"
    assert len(requests) == 1
    assert collect_accounts(output)["status"] == "complete"
    assert len(requests) == 17
    capture = load_capture(output)
    assert len(cast(list[object], capture["accounts"])) == 4
    assert len(requests) == 17
    with pytest.raises(ValueError):
        collect_accounts(output)
    assert len(requests) == 17


def test_network_failure_is_preserved_and_not_retried(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    output = tmp_path / "capture"
    requests = network(monkeypatch, output, fail_at=3)
    fetch_leaderboard(output)
    result = collect_accounts(output)
    assert result["status"] == "partial"
    assert len(requests) == 3
    assert load_capture(output)["manifest"] == result


def test_hash_tampering_prevents_any_further_request(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    output = tmp_path / "capture"
    requests = network(monkeypatch, output)
    fetch_leaderboard(output)
    (output / "leaderboard.json").write_bytes(b"{}")
    with pytest.raises(ValueError, match="hash"):
        collect_accounts(output)
    assert len(requests) == 1


def test_existing_output_is_not_overwritten(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    requests = network(monkeypatch, tmp_path)
    with pytest.raises(ValueError, match="exist"):
        fetch_leaderboard(tmp_path)
    assert not requests


def test_rate_limit_archives_response_and_never_retries(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    output = tmp_path / "capture"
    network(monkeypatch, output)
    attempts = 0

    def limited(request: Request, *, timeout: int) -> Response:
        nonlocal attempts
        attempts += 1
        raise HTTPError(request.full_url, 429, "limited", Message(), io.BytesIO(b'{"error":"limited"}'))

    monkeypatch.setattr("quant.whale_data.urlopen", limited)
    manifest = fetch_leaderboard(output)
    assert manifest["status"] == "partial"
    assert attempts == 1
    assert (output / "leaderboard.json").read_bytes() == b'{"error":"limited"}'
    assert load_capture(output)["manifest"] == manifest


def test_cap_saturation_is_explicit_without_pagination(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    output = tmp_path / "capture"
    network(monkeypatch, output)
    fetch_leaderboard(output)
    declaration = json.loads((output / "declaration.json").read_bytes())
    requests: list[str] = []

    def history(request: Request, *, timeout: int) -> Response:
        payload = json.loads(cast(bytes, request.data))
        kind = payload["type"]
        requests.append(kind)
        if kind in ("userFillsByTime", "userFunding"):
            assert payload["endTime"] == declaration["end_ms"]
            result: object = [{"time": payload["endTime"]}] * (2000 if kind == "userFillsByTime" else 500)
        else:
            result = {} if kind == "clearinghouseState" else []
        return Response(json.dumps(result).encode())

    monkeypatch.setattr("quant.whale_data.urlopen", history)
    collect_accounts(output)
    accounts = cast(list[dict[str, object]], load_capture(output)["accounts"])
    assert all(account["fills_truncated"] and account["funding_truncated"] for account in accounts)
    assert len(requests) == 16


def test_manifest_wrong_request_owner_rejected(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    output = tmp_path / "capture"
    network(monkeypatch, output)
    fetch_leaderboard(output)
    collect_accounts(output)
    path = output / "manifest.json"
    manifest = json.loads(path.read_bytes())
    manifest["files"][1]["request"]["user"] = "0x" + "f" * 40
    path.write_text(json.dumps(manifest))
    with pytest.raises(ValueError, match="request"):
        load_capture(output)


def test_active_only_selection_requires_positive_volume_and_takes_one() -> None:
    source = leaderboard()
    rows = cast(list[dict[str, object]], source["leaderboardRows"])
    rows.append(row(6, "100000", volume="0"))
    selected = select_cohort(source, active_only=True)
    assert [item["address"] for item in selected] == ["0x" + f"{2:040x}"]


def test_posthoc_active_capture_reuses_cache_without_new_get(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    original = tmp_path / "original"
    requests = network(monkeypatch, original)
    fetch_leaderboard(original)
    active = tmp_path / "active"
    assert fetch_leaderboard(active, active_only=True, cached_from=original)["status"] == "leaderboard_ready"
    assert len(requests) == 1
    assert collect_accounts(active)["status"] == "complete"
    assert len(requests) == 5
    loaded = load_capture(active)
    declaration = cast(dict[str, object], loaded["declaration"])
    assert declaration["posthoc"] is True
    assert declaration["leaderboard_cached"] is True
    assert cast(int, declaration["end_ms"]) - cast(int, declaration["start_ms"]) == 30 * 86_400_000
    assert len(cast(list[object], loaded["accounts"])) == 1


def test_numeric_json_overflow_archived_but_rejected(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    output = tmp_path / "overflow"
    network(monkeypatch, output)
    payload = json.dumps(leaderboard()).replace('"displayName": null', '"displayName": 1e999').encode()
    monkeypatch.setattr("quant.whale_data.urlopen", lambda *args, **kwargs: Response(payload))
    assert fetch_leaderboard(output)["status"] == "partial"
    assert (output / "leaderboard.json").read_bytes() == payload
