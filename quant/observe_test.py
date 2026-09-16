from __future__ import annotations

import json
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import cast
from urllib.error import URLError

import pytest

from quant import data
from quant.batch import MARKETS
from quant.observe import collect_observation, collect_series

NOW = 2000 * data.HOUR_MS + 123_456
END = NOW // data.HOUR_MS * data.HOUR_MS
START = END - 180 * data.HOUR_MS
Response = Callable[[str, dict[str, object]], object]


@pytest.mark.parametrize("samples", [True, 0, -1, 2162, 1.5])
def test_series_rejects_invalid_count_before_output(tmp_path: Path, samples: int) -> None:
    output = tmp_path / "study"
    with pytest.raises(ValueError, match="samples"):
        collect_series(output, samples=samples)
    assert not output.exists()


def test_series_rejects_network_before_output(tmp_path: Path) -> None:
    output = tmp_path / "study"
    with pytest.raises(ValueError, match="network"):
        collect_series(output, samples=1, network="invalid")
    assert not output.exists()


def test_series_records_partial_failure_without_claiming_completion(
    tmp_path: Path, public_network: None, monkeypatch: pytest.MonkeyPatch
) -> None:
    def fail_book(network: str, payload: dict[str, object]) -> object:
        if payload["type"] == "l2Book" and payload["coin"] == "BTC":
            raise URLError("public request unavailable")
        return response(network, payload)

    monkeypatch.setattr(data, "_post", fail_book)
    summary = collect_series(tmp_path, samples=1)
    assert summary["complete"] is False and summary["failed_samples"] == 1
    assert len(list(tmp_path.glob("snapshot-*.json"))) == 1


@pytest.mark.parametrize("fault", ["none", "clock_jump", "late"])
def test_series_hourly_cadence_and_fail_closed_clock(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, fault: str
) -> None:
    elapsed = [0.0]
    wall_jump = [0]
    waits: list[float] = []

    def sleep(seconds: float) -> None:
        waits.append(seconds)
        elapsed[0] += seconds
        if fault == "clock_jump":
            wall_jump[0] = 5000
        elif fault == "late":
            elapsed[0] += 4000

    def network(network: str, payload: dict[str, object]) -> object:
        instant = NOW + round(elapsed[0] * 1000) + wall_jump[0]
        end = instant // data.HOUR_MS * data.HOUR_MS
        with monkeypatch.context() as local:
            local.setattr(sys.modules[__name__], "NOW", instant)
            local.setattr(sys.modules[__name__], "END", end)
            local.setattr(sys.modules[__name__], "START", end - 180 * data.HOUR_MS)
            return response(network, payload)

    monkeypatch.setattr(time, "monotonic", lambda: elapsed[0])
    monkeypatch.setattr(time, "time_ns", lambda: (NOW + round(elapsed[0] * 1000) + wall_jump[0]) * 1_000_000)
    monkeypatch.setattr(time, "sleep", sleep)
    monkeypatch.setattr(data, "_post", network)
    if fault == "none":
        summary = collect_series(tmp_path, samples=2)
        starts = sorted(json.loads(path.read_text())["started_at_ms"] for path in tmp_path.glob("snapshot-*.json"))
        assert starts == [NOW, NOW + data.HOUR_MS]
        assert summary["completed_samples"] == 2 and summary["failed_samples"] == 0
        assert summary["live_eligible"] is False
    else:
        with pytest.raises(ValueError, match="clock|deadline"):
            collect_series(tmp_path, samples=2)
        assert len(list(tmp_path.glob("snapshot-*.json"))) == 1
    assert waits and max(waits) <= 30


def response(network: str, payload: dict[str, object]) -> object:
    dex = payload.get("dex", "")
    names = [market.coin for market in MARKETS if (":" in market.coin) == (dex == "xyz")]
    meta: dict[str, object] = {
        "universe": [{"name": coin, "szDecimals": 3, "maxLeverage": 10} for coin in names],
        "collateralToken": 0,
        "marginTables": [],
    }
    match payload["type"]:
        case "metaAndAssetCtxs":
            return [
                meta,
                [{"oraclePx": "100", "markPx": "100.1", "funding": "0.0001", "openInterest": "30"} for _ in names],
            ]
        case "meta":
            return meta
        case "l2Book":
            return {
                "coin": payload["coin"],
                "time": NOW - 500,
                "levels": [
                    [{"px": "99", "sz": "2", "n": 3}, {"px": "98", "sz": "1", "n": 1}],
                    [{"px": "101", "sz": "2", "n": 1}, {"px": "102", "sz": "3", "n": 2}],
                ],
            }
        case "candleSnapshot":
            request = cast(dict[str, object], payload["req"])
            assert request["startTime"] == START
            assert request["endTime"] == END - 1
            return [
                {
                    "t": timestamp,
                    "T": timestamp + data.HOUR_MS - 1,
                    "s": request["coin"],
                    "i": "1h",
                    "o": "100",
                    "h": "101",
                    "l": "99",
                    "c": "100",
                    "v": "3",
                    "n": 8,
                }
                for timestamp in range(START, END, data.HOUR_MS)
            ]
        case "fundingHistory":
            return [
                {"coin": payload["coin"], "time": timestamp, "fundingRate": "0.0001", "premium": "0.0002"}
                for timestamp in range(START, END, data.HOUR_MS)
            ]
        case _:
            raise AssertionError(f"Undeclared public request: {payload['type']}")


@pytest.fixture
def public_network(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(time, "time_ns", lambda: NOW * 1_000_000)
    monkeypatch.setattr(data, "_post", response)


def snapshot(result: dict[str, object]) -> dict[str, object]:
    return cast(dict[str, object], json.loads(Path(cast(str, result["snapshot_file"])).read_text()))


def market(result: dict[str, object], coin: str = "BTC") -> dict[str, object]:
    return next(row for row in cast(list[dict[str, object]], snapshot(result)["markets"]) if row["coin"] == coin)


def component(result: dict[str, object], name: str, coin: str = "BTC") -> dict[str, object]:
    return cast(dict[str, object], market(result, coin)[name])


def test_rejects_unknown_network_before_creating_output(tmp_path: Path) -> None:
    output = tmp_path / "observations"
    with pytest.raises(ValueError, match="mainnet or testnet"):
        collect_observation(output, network="production")
    assert not output.exists()


def test_declares_full_universe_before_any_network_read(
    tmp_path: Path, public_network: None, monkeypatch: pytest.MonkeyPatch
) -> None:
    def declared(network: str, payload: dict[str, object]) -> object:
        declaration = json.loads((tmp_path / "declaration.json").read_text())
        assert len(declaration["markets"]) == 11
        assert declaration["candidate"] == "breakout_168_48"
        assert declaration["controls"] == {"flat": 0, "long": 1, "short": -1}
        assert declaration["minimum_horizon_days"] == 90
        assert declaration["minimum_closed_positions_per_market"] == 30
        assert declaration["earliest_judgment_ms"] == NOW + 90 * 24 * data.HOUR_MS
        assert "observe.py" in declaration["code_sha256"]
        assert "forward.py" in declaration["code_sha256"]
        assert declaration["forward_protocol"]["entry_notional_usdc"] == "25"
        assert set(declaration["forward_protocol"]["cost_cases"]) == {"base", "stress"}
        return response(network, payload)

    monkeypatch.setattr(data, "_post", declared)
    result = collect_observation(tmp_path)
    assert result["complete"] is True
    assert result["observed_markets"] == 11
    assert result["failed_markets"] == 0


def test_persists_closed_history_and_diagnostic_without_pnl(tmp_path: Path, public_network: None) -> None:
    result = collect_observation(tmp_path)
    history = cast(dict[str, object], component(result, "history")["dataset"])
    assert history["end_ms"] == END < NOW
    assert len(cast(list[object], history["candles"])) == 180
    assert len(cast(list[object], history["funding"])) == 180
    assert history["source"] == data.ENDPOINTS["mainnet"]
    assert component(result, "diagnostic") == {
        "status": "observed",
        "diagnostic_warmup_reset_direction": 0.0,
        "continuous_position": False,
        "latest_closed_candle_end_ms": END,
        "observed_at_ms": NOW,
    }
    assert result["performance_evaluated"] is False
    assert result["live_eligible"] is False
    assert "markets" not in result


def test_rwa_session_and_oracle_freshness_are_explicitly_unknown(tmp_path: Path, public_network: None) -> None:
    result = collect_observation(tmp_path)
    assert component(result, "pricing_session", "xyz:GOLD")["status"] == "unknown"
    assert component(result, "context", "xyz:GOLD")["source_timestamp_verified"] is False


def test_appends_unique_snapshot_without_overwriting_declaration(tmp_path: Path, public_network: None) -> None:
    first = collect_observation(tmp_path)
    original_snapshot = Path(cast(str, first["snapshot_file"])).read_bytes()
    original_declaration = (tmp_path / "declaration.json").read_bytes()
    second = collect_observation(tmp_path)
    assert first["snapshot_file"] != second["snapshot_file"]
    assert Path(cast(str, first["snapshot_file"])).read_bytes() == original_snapshot
    assert (tmp_path / "declaration.json").read_bytes() == original_declaration


@pytest.mark.parametrize("mutation", ["candidate", "code", "unknown", "boolean", "future"])
def test_changed_declaration_rejected_before_network(
    tmp_path: Path, public_network: None, monkeypatch: pytest.MonkeyPatch, mutation: str
) -> None:
    collect_observation(tmp_path)
    path = tmp_path / "declaration.json"
    declaration = json.loads(path.read_text())
    if mutation == "candidate":
        declaration["candidate"] = "breakout_24_12"
    elif mutation == "code":
        declaration["code_sha256"]["observe.py"] = "0" * 64
    elif mutation == "unknown":
        declaration["secret_override"] = True
    elif mutation == "boolean":
        declaration["schema_version"] = True
    else:
        declaration["declared_at_ms"] = NOW + 1
    path.write_text(json.dumps(declaration))

    def no_network(network: str, payload: dict[str, object]) -> object:
        pytest.fail("Network accessed after invalid declaration")

    monkeypatch.setattr(data, "_post", no_network)
    with pytest.raises(ValueError):
        collect_observation(tmp_path)


def test_network_change_rejected_on_repeat(tmp_path: Path, public_network: None) -> None:
    collect_observation(tmp_path)
    with pytest.raises(ValueError, match="configuration"):
        collect_observation(tmp_path, network="testnet")


@pytest.mark.parametrize(
    "mutation",
    [
        "stale",
        "future",
        "symbol",
        "crossed",
        "empty",
        "too_many",
        "unsorted",
        "duplicate",
        "negative",
        "nonfinite",
        "boolean_count",
        "unknown",
    ],
)
def test_invalid_books_record_partial_market(
    tmp_path: Path, public_network: None, monkeypatch: pytest.MonkeyPatch, mutation: str
) -> None:
    def bad_book(network: str, payload: dict[str, object]) -> object:
        raw = response(network, payload)
        if payload["type"] != "l2Book" or payload["coin"] != "BTC":
            return raw
        row = cast(dict[str, object], raw)
        levels = cast(list[list[dict[str, object]]], row["levels"])
        match mutation:
            case "stale":
                row["time"] = NOW - 30_001
            case "future":
                row["time"] = NOW + 2_001
            case "symbol":
                row["coin"] = "xyz:BTC"
            case "crossed":
                levels[0][0]["px"] = "102"
            case "empty":
                levels[0] = []
            case "too_many":
                levels[0] *= 11
            case "unsorted":
                levels[1].reverse()
            case "duplicate":
                levels[0][1]["px"] = "99"
            case "negative":
                levels[0][0]["sz"] = "-1"
            case "nonfinite":
                levels[0][0]["px"] = "NaN"
            case "boolean_count":
                levels[0][0]["n"] = True
            case "unknown":
                row["surprise"] = True
        return row

    monkeypatch.setattr(data, "_post", bad_book)
    result = collect_observation(tmp_path)
    assert result["complete"] is False
    assert result["failed_markets"] == 1
    assert component(result, "book")["status"] == "unavailable"
    assert component(result, "history")["status"] == "observed"


@pytest.mark.parametrize(
    "mutation",
    [
        "missing",
        "unqualified",
        "collateral",
        "boolean_collateral",
        "length",
        "duplicate",
        "negative_oracle",
        "delisted",
        "unknown_context",
    ],
)
def test_invalid_contexts_are_not_silently_omitted(
    tmp_path: Path, public_network: None, monkeypatch: pytest.MonkeyPatch, mutation: str
) -> None:
    def bad_context(network: str, payload: dict[str, object]) -> object:
        raw = response(network, payload)
        if payload["type"] != "metaAndAssetCtxs" or payload["dex"] != "xyz":
            return raw
        meta, contexts = cast(tuple[dict[str, object], list[dict[str, object]]], raw)
        universe = cast(list[dict[str, object]], meta["universe"])
        match mutation:
            case "missing":
                universe.pop(0)
                contexts.pop(0)
            case "unqualified":
                universe[0]["name"] = "GOLD"
            case "collateral":
                meta["collateralToken"] = 1
            case "boolean_collateral":
                meta["collateralToken"] = False
            case "length":
                contexts.pop()
            case "duplicate":
                universe[1]["name"] = "xyz:GOLD"
            case "negative_oracle":
                contexts[0]["oraclePx"] = "-1"
            case "delisted":
                universe[0]["isDelisted"] = True
            case "unknown_context":
                contexts[0]["surprise"] = "1"
        return raw

    monkeypatch.setattr(data, "_post", bad_context)
    result = collect_observation(tmp_path)
    assert component(result, "context", "xyz:GOLD")["status"] == "unavailable"
    assert result["complete"] is False
    assert len(cast(list[object], snapshot(result)["markets"])) == 11


def test_network_failure_preserves_each_failed_market(
    tmp_path: Path, public_network: None, monkeypatch: pytest.MonkeyPatch
) -> None:
    def offline(network: str, payload: dict[str, object]) -> object:
        raise URLError("fixture network unavailable")

    monkeypatch.setattr(data, "_post", offline)
    result = collect_observation(tmp_path)
    assert result["failed_markets"] == 11
    assert result["complete"] is False
    assert component(result, "diagnostic")["status"] == "unavailable"


def test_programmer_failure_is_not_recorded_as_network_outage(
    tmp_path: Path, public_network: None, monkeypatch: pytest.MonkeyPatch
) -> None:
    def bug(network: str, payload: dict[str, object]) -> object:
        raise RuntimeError("fixture programmer bug")

    monkeypatch.setattr(data, "_post", bug)
    with pytest.raises(RuntimeError, match="programmer bug"):
        collect_observation(tmp_path)
    assert (tmp_path / "declaration.json").is_file()
    assert not list(tmp_path.glob("snapshot-*.json"))


def test_future_candle_is_rejected_not_used_for_diagnostic(
    tmp_path: Path, public_network: None, monkeypatch: pytest.MonkeyPatch
) -> None:
    def future(network: str, payload: dict[str, object]) -> object:
        raw = response(network, payload)
        if payload["type"] == "candleSnapshot":
            bars = cast(list[dict[str, object]], raw)
            bars[-1]["T"] = END + data.HOUR_MS - 1
        return raw

    monkeypatch.setattr(data, "_post", future)
    result = collect_observation(tmp_path)
    assert component(result, "history")["status"] == "unavailable"
    assert component(result, "diagnostic")["status"] == "unavailable"


def test_missing_history_does_not_invent_closed_candles(
    tmp_path: Path, public_network: None, monkeypatch: pytest.MonkeyPatch
) -> None:
    def missing(network: str, payload: dict[str, object]) -> object:
        raw = response(network, payload)
        if payload["type"] == "candleSnapshot":
            return cast(list[object], raw)[:-1]
        return raw

    monkeypatch.setattr(data, "_post", missing)
    result = collect_observation(tmp_path)
    assert result["failed_markets"] == 11
    assert "Incomplete candle coverage" in str(component(result, "history")["reason"])


@pytest.mark.parametrize(
    ("scale", "changed", "expected"),
    [
        ("1.0", "1970-01-01T00:00:00", "observed"),
        ("0", "2026-09-16T12:34:56.123456789Z", "observed"),
        ("NaN", "1970-01-01T00:00:00", "unavailable"),
        ("Infinity", "1970-01-01T00:00:00", "unavailable"),
        ("-0.1", "1970-01-01T00:00:00", "unavailable"),
        (True, "1970-01-01T00:00:00", "unavailable"),
        ("1.0", "1970-01-01", "unavailable"),
        ("1.0", "2026-02-30T00:00:00", "unavailable"),
        ("1.0", False, "unavailable"),
    ],
)
def test_fee_scale_metadata_is_preserved_without_assuming_actual_fees(
    tmp_path: Path,
    public_network: None,
    monkeypatch: pytest.MonkeyPatch,
    scale: object,
    changed: object,
    expected: str,
) -> None:
    def fee_metadata(network: str, payload: dict[str, object]) -> object:
        raw = response(network, payload)
        if payload["type"] == "metaAndAssetCtxs" and payload["dex"] == "xyz":
            meta = cast(list[dict[str, object]], raw)[0]
            asset = cast(list[dict[str, object]], meta["universe"])[0]
            asset["deployerFeeScale"] = scale
            asset["lastFeeScaleChangeTime"] = changed
        return raw

    monkeypatch.setattr(data, "_post", fee_metadata)
    result = collect_observation(tmp_path)
    context = component(result, "context", "xyz:GOLD")
    assert context["status"] == expected
    if expected == "observed":
        asset = cast(dict[str, object], context["metadata"])
        assert asset["deployerFeeScale"] == scale
        assert asset["lastFeeScaleChangeTime"] == changed
        assert "fee_bps" not in context
