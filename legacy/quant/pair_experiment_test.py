from __future__ import annotations

import json
from decimal import Decimal
from email.message import Message
from pathlib import Path
from urllib.error import HTTPError

import pytest

from quant import data
from quant.pair_experiment import COINS, run_pairs
from quant.public_http import PublicRequestBudgetError


def _metadata(dex: str) -> dict[str, object]:
    return {
        "collateralToken": 0,
        "universe": [
            {"name": coin, "szDecimals": 4}
            for coin in COINS
            if (coin.split(":", 1)[0] if ":" in coin else "native") == dex
        ],
    }


def _network(monkeypatch: pytest.MonkeyPatch, output: Path) -> list[str]:
    calls: list[str] = []

    def post(network: str, payload: dict[str, object]) -> object:
        assert network == "mainnet"
        # The declaration must exist before the first request, not after seeing prices.
        assert (output / "declaration.json").is_file()
        kind = str(payload["type"])
        calls.append(kind)
        if kind == "meta":
            return _metadata(str(payload.get("dex", "native")))
        if kind == "candleSnapshot":
            request = payload["req"]
            assert isinstance(request, dict)
            start, end = int(request["startTime"]), int(request["endTime"]) + 1
            return [
                {
                    "t": t,
                    "T": t + 299999,
                    "s": request["coin"],
                    "i": "5m",
                    "o": "100",
                    "h": "100",
                    "l": "100",
                    "c": "100",
                    "v": "10",
                    "n": 10,
                }
                for t in range(start, end, 300000)
            ]
        assert kind == "fundingHistory"
        funding_start, funding_end = payload["startTime"], payload["endTime"]
        assert isinstance(funding_start, int) and isinstance(funding_end, int)
        return [
            {"coin": payload["coin"], "fundingRate": "0", "premium": "0", "time": t}
            for t in range(funding_start, funding_end + 1, data.HOUR_MS)
        ]

    monkeypatch.setattr(data, "_post", post)
    return calls


@pytest.mark.parametrize("hours", [True, 0, 167, 337])
def test_pair_experiment_rejects_unbounded_window_before_creating_directory(tmp_path: Path, hours: int) -> None:
    output = tmp_path / "run"
    with pytest.raises(ValueError, match="hours"):
        run_pairs(output, hours=hours)
    assert not output.exists()


def test_pair_experiment_never_reuses_directory(tmp_path: Path) -> None:
    with pytest.raises(FileExistsError):
        run_pairs(tmp_path)


def test_pair_experiment_downloads_shared_symbol_once_and_replays_offline(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    output = tmp_path / "run"
    calls = _network(monkeypatch, output)
    report = run_pairs(output, hours=168)
    assert calls.count("candleSnapshot") == len(COINS) == 7
    assert calls.count("fundingHistory") == 7
    before = {path.name: path.read_bytes() for path in output.iterdir()}

    def forbidden(network: str, payload: dict[str, object]) -> object:
        pytest.fail("offline replay called the network")

    monkeypatch.setattr(data, "_post", forbidden)
    assert run_pairs(output, hours=168, replay=True) == report
    assert {path.name: path.read_bytes() for path in output.iterdir()} == before


@pytest.mark.parametrize(
    "failure",
    [
        HTTPError("https://api.hyperliquid.xyz/info", 429, "limited", Message(), None),
        PublicRequestBudgetError("budget exhausted"),
    ],
)
def test_pair_experiment_stops_every_request_after_limit(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, failure: Exception
) -> None:
    output = tmp_path / "run"
    calls = 0

    def post(network: str, payload: dict[str, object]) -> object:
        nonlocal calls
        calls += 1
        raise failure

    monkeypatch.setattr(data, "_post", post)
    report = run_pairs(output, hours=168)
    assert calls == 1
    results = report["results"]
    assert isinstance(results, list) and len(results) == 4
    assert all(result["decision"] == "untestable" for result in results)


def test_pair_experiment_rejects_non_usdc_metadata_without_fetching_history(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    calls: list[str] = []

    def post(network: str, payload: dict[str, object]) -> object:
        calls.append(str(payload["type"]))
        return {"collateralToken": 1, "universe": []}

    monkeypatch.setattr(data, "_post", post)
    run_pairs(tmp_path / "run", hours=168)
    assert calls == ["meta", "meta"]


@pytest.mark.parametrize("precision", [7, -1, True])
def test_pair_experiment_rejects_unsupported_lot_precision(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, precision: int
) -> None:
    calls: list[str] = []

    def post(network: str, payload: dict[str, object]) -> object:
        calls.append(str(payload["type"]))
        dex = str(payload.get("dex", "native"))
        return {
            "collateralToken": 0,
            "universe": [{"name": "BTC" if dex == "native" else "xyz:GOLD", "szDecimals": precision}],
        }

    monkeypatch.setattr(data, "_post", post)
    run_pairs(tmp_path / "run", hours=168)
    assert calls == ["meta", "meta"]


@pytest.mark.parametrize("artifact", ["summary.json", "pair-1-report.json"])
def test_pair_replay_rejects_nested_report_tampering_without_overwrite(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, artifact: str
) -> None:
    output = tmp_path / "run"
    _network(monkeypatch, output)
    run_pairs(output, hours=168)
    path = output / artifact
    raw = json.loads(path.read_text())
    raw["live_eligible"] = True
    path.write_text(json.dumps(raw))
    preserved = path.read_bytes()
    with pytest.raises(ValueError, match="recomputation"):
        run_pairs(output, hours=168, replay=True)
    assert path.read_bytes() == preserved


def test_pair_replay_rejects_changed_window_and_dataset_provenance(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    output = tmp_path / "run"
    _network(monkeypatch, output)
    run_pairs(output, hours=168)
    with pytest.raises(ValueError, match="parameters"):
        run_pairs(output, hours=169, replay=True)
    path = output / "BTC-dataset.json"
    dataset = json.loads(path.read_text())
    dataset["candles"][0]["volume"] = str(Decimal("99"))
    path.write_text(json.dumps(dataset))
    with pytest.raises(ValueError, match="provenance"):
        run_pairs(output, hours=168, replay=True)


def test_pair_experiment_stops_if_dataset_request_is_rate_limited(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    output = tmp_path / "run"
    calls: list[str] = []

    def post(network: str, payload: dict[str, object]) -> object:
        kind = str(payload["type"])
        calls.append(kind)
        if kind == "meta":
            return _metadata(str(payload.get("dex", "native")))
        raise HTTPError("https://api.hyperliquid.xyz/info", 429, "limited", Message(), None)

    monkeypatch.setattr(data, "_post", post)
    run_pairs(output, hours=168)
    assert calls == ["meta", "meta", "meta", "candleSnapshot"]
    assert not list(output.glob("*-dataset.json"))


def test_pair_replay_rejects_metadata_and_manifest_tampering(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    output = tmp_path / "run"
    _network(monkeypatch, output)
    run_pairs(output, hours=168)
    path = output / "collection.json"
    manifest = json.loads(path.read_text())
    manifest["datasets"][0]["unexpected"] = True
    path.write_text(json.dumps(manifest))
    with pytest.raises(ValueError, match="exactly these fields"):
        run_pairs(output, hours=168, replay=True)


def test_pair_replay_refuses_symlink_artifacts(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    output = tmp_path / "run"
    _network(monkeypatch, output)
    run_pairs(output, hours=168)
    path = output / "BTC-dataset.json"
    original = output / "original.json"
    path.rename(original)
    path.symlink_to(original)
    with pytest.raises(ValueError, match="regular files"):
        run_pairs(output, hours=168, replay=True)


@pytest.mark.parametrize("change", ["unknown_field", "code_hash", "pair_order"])
def test_pair_replay_refuses_changed_declaration(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, change: str) -> None:
    output = tmp_path / "run"
    _network(monkeypatch, output)
    run_pairs(output, hours=168)
    path = output / "declaration.json"
    declaration = json.loads(path.read_text())
    if change == "unknown_field":
        declaration["unexpected"] = True
    elif change == "code_hash":
        declaration["code_sha256"]["relative.py"] = "0" * 64
    else:
        declaration["pairs"].reverse()
    path.write_text(json.dumps(declaration))
    with pytest.raises(ValueError, match="parameters or current code"):
        run_pairs(output, hours=168, replay=True)
