from __future__ import annotations

import hashlib
import io
import json
import time
from copy import deepcopy
from email.message import Message
from pathlib import Path
from typing import TypedDict
from urllib.error import HTTPError
from urllib.request import Request

import pytest

from quant import carry_data, data, public_http

DAY = 24 * data.HOUR_MS
END = 300 * DAY


class SpotMeta(TypedDict):
    tokens: list[dict[str, object]]
    universe: list[dict[str, object]]


class PerpMeta(TypedDict):
    collateralToken: object
    universe: list[dict[str, object]]


def spot_meta() -> SpotMeta:
    return {
        "tokens": [
            {"name": "USDC", "index": 0, "szDecimals": 8, "weiDecimals": 8, "tokenId": "0x01", "isCanonical": True},
            {"name": "HYPE", "index": 150, "szDecimals": 2, "weiDecimals": 8, "tokenId": "0x02", "isCanonical": False},
        ],
        "universe": [{"name": "@107", "index": 107, "tokens": [150, 0], "isCanonical": False}],
    }


def perp_meta() -> PerpMeta:
    return {"collateralToken": 0, "universe": [{"name": "HYPE", "szDecimals": 3, "maxLeverage": 10}]}


def test_resolves_native_identity_without_treating_canonical_flag_as_active() -> None:
    assert carry_data.parse_spot_metadata(spot_meta()) == ("@107", 2)
    assert carry_data.parse_perp_precision(perp_meta()) == 3


@pytest.mark.parametrize(
    "field,value",
    [("s", "HYPE"), ("i", "5m"), ("t", True), ("T", 2), ("o", "NaN"), ("l", "12"), ("v", "0"), ("n", 0), ("typo", "x")],
)
def test_spot_parser_rejects_malformed_or_inactive_candles(field: str, value: object) -> None:
    row: dict[str, object] = {
        "t": 0,
        "T": data.HOUR_MS - 1,
        "s": "@107",
        "i": "1h",
        "o": "10",
        "h": "11",
        "l": "9",
        "c": "10",
        "v": "5",
        "n": 2,
    }
    row[field] = value
    with pytest.raises(ValueError):
        carry_data.parse_spot_candles([row], symbol="@107", start_ms=0, end_ms=data.HOUR_MS)


def test_spot_parser_rejects_gaps_instead_of_filling() -> None:
    with pytest.raises(ValueError, match="coverage"):
        carry_data.parse_spot_candles([], symbol="@107", start_ms=0, end_ms=data.HOUR_MS)


@pytest.mark.parametrize(
    "change", ["quote", "native", "duplicate", "pair", "unknown", "bool_precision", "pair_name", "reserved_pair"]
)
def test_rejects_ambiguous_or_wrong_spot_metadata(change: str) -> None:
    value = spot_meta()
    if change == "quote":
        value["tokens"][0]["name"] = "USDH"
    elif change == "native":
        value["tokens"][1]["index"] = 151
        value["universe"][0]["tokens"] = [151, 0]
    elif change == "duplicate":
        value["tokens"].append(deepcopy(value["tokens"][1]))
    elif change == "pair":
        value["universe"].append({**value["universe"][0], "index": 108, "name": "@108"})
    elif change == "unknown":
        value["tokens"][1]["typo"] = 1
    elif change == "bool_precision":
        value["tokens"][1]["szDecimals"] = True
    elif change == "pair_name":
        value["universe"][0]["name"] = "HYPE/USDC"
    else:
        value["universe"][0].update(index=0, name="PURR/USDC")
    with pytest.raises(ValueError):
        carry_data.parse_spot_metadata(value)


@pytest.mark.parametrize("change", ["collateral", "duplicate", "delisted", "precision", "unknown"])
def test_rejects_invalid_perp_metadata(change: str) -> None:
    value = perp_meta()
    if change == "collateral":
        value["collateralToken"] = False
    elif change == "duplicate":
        value["universe"].append(deepcopy(value["universe"][0]))
    elif change == "delisted":
        value["universe"][0]["isDelisted"] = True
    elif change == "precision":
        value["universe"][0]["szDecimals"] = 7
    else:
        value["universe"][0]["typo"] = 1
    with pytest.raises(ValueError):
        carry_data.parse_perp_precision(value)


def network(monkeypatch: pytest.MonkeyPatch, output: Path, *, fail: str = "") -> list[str]:
    calls: list[str] = []
    now = [float(END // 1000 + 100)]
    monkeypatch.setattr(time, "time_ns", lambda: (END + 100_000) * 1_000_000)
    monkeypatch.setattr(time, "time", lambda: now[0])
    monkeypatch.setattr(time, "sleep", lambda seconds: now.__setitem__(0, now[0] + seconds))
    monkeypatch.setattr(public_http, "_state_path", lambda: output.parent / "pacing.json")

    def respond(request: Request, *, timeout: int) -> io.BytesIO:
        assert (output / "declaration.json").is_file()
        assert isinstance(request.data, bytes)
        payload = json.loads(request.data)
        kind = payload["type"]
        calls.append(kind)
        if fail == kind:
            raise HTTPError(request.full_url, 429, "limited", Message(), None)
        if kind == "spotMeta":
            value: object = spot_meta()
        elif kind == "meta":
            value = perp_meta()
        elif kind == "candleSnapshot":
            req = payload["req"]
            value = [
                {
                    "t": t,
                    "T": t + data.HOUR_MS - 1,
                    "s": req["coin"],
                    "i": "1h",
                    "o": "10",
                    "h": "11",
                    "l": "9",
                    "c": "10",
                    "v": "10",
                    "n": 3,
                }
                for t in range(req["startTime"], req["endTime"] + 1, data.HOUR_MS)
            ]
            if fail == "inactive_spot" and req["coin"].startswith("@"):
                value[0]["v"] = "0"
        else:
            assert kind == "fundingHistory"
            value = [
                {"coin": "HYPE", "time": t, "fundingRate": "0.0001", "premium": "0"}
                for t in range(payload["startTime"], payload["endTime"] + 1, data.HOUR_MS)
            ]
            if fail == "funding_empty":
                value = []
        return io.BytesIO(json.dumps(value).encode())

    monkeypatch.setattr(data, "urlopen", respond)
    return calls


def test_collects_fixed_window_with_actual_funding_then_replays_offline(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    output = tmp_path / "run"
    calls = network(monkeypatch, output)
    summary = carry_data.collect_carry(output)
    assert (summary["status"], summary["request_attempts"], len(calls)) == ("saved", 15, 15)
    before = {path.name: path.read_bytes() for path in output.iterdir()}
    monkeypatch.setattr(data, "urlopen", lambda *args, **kwargs: pytest.fail("offline replay used network"))
    result = carry_data.load_carry(output)
    assert (len(result.spot), len(result.perp.funding), result.sz_decimals, result.spot_symbol) == (
        4800,
        4800,
        2,
        "@107",
    )
    assert (result.perp.start_ms, result.perp.end_ms) == (END - 200 * DAY, END)
    assert result.perp.funding[0].rate != 0
    assert before == {path.name: path.read_bytes() for path in output.iterdir()}
    with pytest.raises(FileExistsError):
        carry_data.collect_carry(output)


@pytest.mark.parametrize("fail", ["spotMeta", "meta", "fundingHistory", "inactive_spot", "funding_empty"])
def test_failures_preserve_partial_artifacts_and_stop_collection(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, fail: str
) -> None:
    output = tmp_path / "run"
    calls = network(monkeypatch, output, fail=fail)
    summary = carry_data.collect_carry(output)
    assert summary["status"] == "untestable"
    assert summary["request_attempts"] == len(calls) <= 20
    if fail not in ("inactive_spot", "funding_empty"):
        assert calls.count(fail) == 1
    else:
        assert (output / "spot-candles.json").is_file()
    with pytest.raises(ValueError, match="untestable"):
        carry_data.load_carry(output)


def test_collection_cannot_escape_parent_attempt_budget(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    output = tmp_path / "run"
    calls = network(monkeypatch, output)
    with public_http.public_request_budget(max_requests=4):
        summary = carry_data.collect_carry(output)
    assert (summary["status"], summary["request_attempts"], len(calls)) == ("untestable", 4, 4)
    assert "budget exhausted" in str(summary["reason"])


@pytest.mark.parametrize(
    "artifact",
    ["spot-metadata.json", "perp-metadata.json", "spot-candles.json", "perp-dataset.json", "declaration.json"],
)
def test_replay_rejects_artifact_tampering_without_writes(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, artifact: str
) -> None:
    output = tmp_path / "run"
    network(monkeypatch, output)
    carry_data.collect_carry(output)
    path = output / artifact
    path.write_bytes(path.read_bytes() + b" ")
    before = path.read_bytes()
    with pytest.raises(ValueError, match="provenance"):
        carry_data.load_carry(output)
    assert path.read_bytes() == before


def test_replay_rejects_duplicate_json_keys(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    output = tmp_path / "run"
    network(monkeypatch, output)
    carry_data.collect_carry(output)
    (output / "collection.json").write_text('{"status":"saved","status":"untestable"}')
    with pytest.raises(ValueError, match="Duplicate JSON"):
        carry_data.load_carry(output)


def test_replay_rejects_boolean_version_even_with_rehashed_declaration(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    output = tmp_path / "run"
    network(monkeypatch, output)
    carry_data.collect_carry(output)
    path = output / "declaration.json"
    declaration = json.loads(path.read_text())
    declaration["schema_version"] = True
    path.write_text(json.dumps(declaration))
    manifest_path = output / "collection.json"
    manifest = json.loads(manifest_path.read_text())
    manifest["files"][path.name] = hashlib.sha256(path.read_bytes()).hexdigest()
    manifest_path.write_text(json.dumps(manifest))
    with pytest.raises(ValueError, match="provenance"):
        carry_data.load_carry(output)


def test_replay_rejects_symlink_even_when_bytes_match(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    output = tmp_path / "run"
    network(monkeypatch, output)
    carry_data.collect_carry(output)
    path = output / "spot-metadata.json"
    saved = tmp_path / "original.json"
    path.rename(saved)
    path.symlink_to(saved)
    with pytest.raises(ValueError, match="symlinks"):
        carry_data.load_carry(output)


def test_replay_rejects_future_window_even_with_rehashed_declaration(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    output = tmp_path / "run"
    network(monkeypatch, output)
    carry_data.collect_carry(output)
    path = output / "declaration.json"
    declaration = json.loads(path.read_text())
    declaration["start_ms"] += DAY
    declaration["end_ms"] += DAY
    path.write_text(json.dumps(declaration))
    manifest_path = output / "collection.json"
    manifest = json.loads(manifest_path.read_text())
    manifest["files"][path.name] = hashlib.sha256(path.read_bytes()).hexdigest()
    manifest_path.write_text(json.dumps(manifest))
    with pytest.raises(ValueError, match="future"):
        carry_data.load_carry(output)
