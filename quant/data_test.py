from __future__ import annotations

import json
import time
from dataclasses import replace
from decimal import Decimal
from email.message import Message
from pathlib import Path
from urllib.error import HTTPError, URLError

import pytest

from quant import data
from quant.data import HOUR_MS, Candle, Dataset, Funding, fetch_dataset, load_dataset, save_dataset, validate_dataset


def test_public_rate_limit_retries_are_bounded(monkeypatch: pytest.MonkeyPatch, tmp_path: Path) -> None:
    from quant import public_http

    calls: list[int] = []
    pauses: list[float] = []
    now = [1000.0]

    def sleep(seconds: float) -> None:
        pauses.append(seconds)
        now[0] += seconds

    def limited(*args: object, **kwargs: object) -> object:
        calls.append(1)
        raise HTTPError("https://api.hyperliquid.xyz/info", 429, "rate limited", Message(), None)

    monkeypatch.setattr(data, "urlopen", limited)
    monkeypatch.setattr(public_http, "_state_path", lambda: tmp_path / "pacing.json")
    monkeypatch.setattr(time, "time", lambda: now[0])
    monkeypatch.setattr(time, "sleep", sleep)
    with pytest.raises(HTTPError):
        data._post("mainnet", {"type": "meta"})
    assert len(calls) == 3
    assert pauses == [15, 30]
    assert json.loads((tmp_path / "pacing.json").read_text())["cooldown_until"] == 1105


def dataset() -> Dataset:
    candle = Candle(0, HOUR_MS, Decimal("100"), Decimal("102"), Decimal("99"), Decimal("101"), Decimal("10"), 2)
    return Dataset(
        "testnet",
        "BTC",
        "1h",
        0,
        2 * HOUR_MS,
        3 * HOUR_MS,
        (candle, replace(candle, start_ms=HOUR_MS, end_ms=2 * HOUR_MS)),
        (Funding(76, Decimal("0.0001"), Decimal("0")), Funding(HOUR_MS + 76, Decimal("-0.0002"), Decimal("0"))),
    )


def test_roundtrip_preserves_exact_decimals_and_provenance(tmp_path: Path) -> None:
    path = tmp_path / "data.json"
    save_dataset(dataset(), path)
    assert load_dataset(path) == dataset()


def test_refuses_to_overwrite_dataset(tmp_path: Path) -> None:
    path = tmp_path / "data.json"
    save_dataset(dataset(), path)
    with pytest.raises(FileExistsError):
        save_dataset(dataset(), path)


@pytest.mark.parametrize(
    "invalid",
    [
        replace(dataset(), network="other"),
        replace(dataset(), coin="XYZ:BTC"),
        replace(dataset(), interval="1M"),
        replace(dataset(), start_ms=True),
        replace(dataset(), end_ms=0),
        replace(dataset(), end_ms=4 * HOUR_MS),
        replace(dataset(), start_ms=1),
        replace(dataset(), fetched_at_ms=-1),
    ],
)
def test_rejects_invalid_window(invalid: Dataset) -> None:
    with pytest.raises(ValueError):
        validate_dataset(invalid)


def test_rejects_more_than_5000_candles() -> None:
    with pytest.raises(ValueError, match="5000"):
        validate_dataset(replace(dataset(), end_ms=5001 * HOUR_MS, fetched_at_ms=5002 * HOUR_MS))


@pytest.mark.parametrize("mutation", ["missing", "duplicate", "wrong_end", "nan", "zero", "ohlc", "volume", "trades"])
def test_rejects_bad_candles(mutation: str) -> None:
    original = dataset()
    first, second = original.candles
    changes = {
        "missing": (first,),
        "duplicate": (first, first),
        "wrong_end": (replace(first, end_ms=HOUR_MS - 1), second),
        "nan": (replace(first, close=Decimal("NaN")), second),
        "zero": (replace(first, low=Decimal("0")), second),
        "ohlc": (replace(first, high=Decimal("99")), second),
        "volume": (replace(first, volume=Decimal("-1")), second),
        "trades": (replace(first, trades=True), second),
    }
    with pytest.raises(ValueError):
        validate_dataset(replace(original, candles=changes[mutation]))


@pytest.mark.parametrize("mutation", ["missing", "duplicate", "nan", "negative_time"])
def test_rejects_bad_funding(mutation: str) -> None:
    original = dataset()
    first, second = original.funding
    changes = {
        "missing": (first,),
        "duplicate": (first, first),
        "nan": (replace(first, rate=Decimal("NaN")), second),
        "negative_time": (replace(first, time_ms=-1), second),
    }
    with pytest.raises(ValueError):
        validate_dataset(replace(original, funding=changes[mutation]))


@pytest.mark.parametrize("mutation", ["unknown", "version", "source", "number", "type", "nested"])
def test_rejects_malformed_local_schema(tmp_path: Path, mutation: str) -> None:
    path = tmp_path / "data.json"
    save_dataset(dataset(), path)
    value = json.loads(path.read_text())
    if mutation == "unknown":
        value["typo"] = 1
    elif mutation == "version":
        value["schema_version"] = True
    elif mutation == "source":
        value["source"] = "https://example.com/info"
    elif mutation == "number":
        value["candles"][0]["close"] = 100.0
    elif mutation == "type":
        value["coin"] = []
    else:
        value["candles"][0]["typo"] = 1
    path.write_text(json.dumps(value))
    with pytest.raises(ValueError):
        load_dataset(path)


def test_rejects_duplicate_json_fields(tmp_path: Path) -> None:
    path = tmp_path / "data.json"
    path.write_text('{"network":"mainnet","network":"testnet"}')
    with pytest.raises(ValueError, match="Duplicate"):
        load_dataset(path)


def mock_api(
    monkeypatch: pytest.MonkeyPatch, *, malformed: str = "", coin: str = "BTC", collateral: object = 0
) -> list[dict[str, object]]:
    calls: list[dict[str, object]] = []

    def post(network: str, payload: dict[str, object]) -> object:
        assert network == "testnet"
        calls.append(payload)
        if malformed == "network":
            raise URLError("offline")
        if payload["type"] == "meta":
            result: dict[str, object] = {
                "universe": [{"name": "ETH" if malformed == "symbol" else coin, "isDelisted": malformed == "delisted"}]
            }
            if ":" in coin and malformed != "missing_collateral":
                result["collateralToken"] = collateral
            return result
        if payload["type"] == "candleSnapshot":
            rows = [
                {
                    "t": candle.start_ms,
                    "T": candle.end_ms - 1,
                    "s": coin,
                    "i": "1h",
                    "o": "100",
                    "h": "102",
                    "l": "99",
                    "c": "101",
                    "v": "10",
                    "n": 2,
                }
                for candle in dataset().candles
            ]
            if malformed == "candle":
                rows[0]["s"] = "ETH"
            if malformed == "coverage":
                rows.pop()
            return rows
        cursor = payload["startTime"]
        assert isinstance(cursor, int)
        selected = [item for item in dataset().funding if item.time_ms >= cursor][:1]
        if malformed == "empty":
            return []
        return [
            {
                "coin": "ETH" if malformed == "funding" else coin,
                "time": item.time_ms,
                "fundingRate": str(item.rate),
                "premium": str(item.premium),
            }
            for item in selected
        ]

    monkeypatch.setattr(data, "_post", post)
    return calls


def test_fetch_paginates_short_funding_pages_and_preserves_jitter(monkeypatch: pytest.MonkeyPatch) -> None:
    calls = mock_api(monkeypatch)
    result = fetch_dataset(network="testnet", coin="BTC", interval="1h", start_ms=0, end_ms=2 * HOUR_MS)
    assert result.funding == dataset().funding
    assert [call["startTime"] for call in calls if call["type"] == "fundingHistory"] == [0, HOUR_MS]


@pytest.mark.parametrize("coin", ["kPEPE", "kSHIB", "kBONK"])
def test_fetch_preserves_mixed_case_native_symbol(monkeypatch: pytest.MonkeyPatch, tmp_path: Path, coin: str) -> None:
    calls = mock_api(monkeypatch, coin=coin)
    result = fetch_dataset(network="testnet", coin=coin, interval="1h", start_ms=0, end_ms=2 * HOUR_MS)
    path = tmp_path / "mixed-case.json"
    save_dataset(result, path)
    assert load_dataset(path).coin == coin
    assert [call["coin"] for call in calls if call["type"] == "fundingHistory"] == [coin, coin]


@pytest.mark.parametrize("malformed", ["symbol", "candle", "coverage", "empty", "funding"])
def test_fetch_rejects_incomplete_or_malformed_response(monkeypatch: pytest.MonkeyPatch, malformed: str) -> None:
    mock_api(monkeypatch, malformed=malformed)
    with pytest.raises(ValueError):
        fetch_dataset(network="testnet", coin="BTC", interval="1h", start_ms=0, end_ms=2 * HOUR_MS)


def test_network_failure_propagates(monkeypatch: pytest.MonkeyPatch) -> None:
    mock_api(monkeypatch, malformed="network")
    with pytest.raises(URLError, match="offline"):
        fetch_dataset(network="testnet", coin="BTC", interval="1h", start_ms=0, end_ms=2 * HOUR_MS)


def test_fetch_routes_qualified_symbol_to_dex_metadata(monkeypatch: pytest.MonkeyPatch, tmp_path: Path) -> None:
    calls = mock_api(monkeypatch, coin="xyz:GOLD")
    result = fetch_dataset(network="testnet", coin="xyz:GOLD", interval="1h", start_ms=0, end_ms=2 * HOUR_MS)
    assert calls[0] == {"type": "meta", "dex": "xyz"}
    assert result.coin == "xyz:GOLD"
    assert calls[1] == {
        "type": "candleSnapshot",
        "req": {"coin": "xyz:GOLD", "interval": "1h", "startTime": 0, "endTime": 2 * HOUR_MS - 1},
    }
    assert all(call["coin"] == "xyz:GOLD" for call in calls if call["type"] == "fundingHistory")
    path = tmp_path / "gold.json"
    save_dataset(result, path)
    assert load_dataset(path) == result


@pytest.mark.parametrize("collateral", [1, 7, "0", False, None])
def test_qualified_source_rejects_non_usdc_collateral(monkeypatch: pytest.MonkeyPatch, collateral: object) -> None:
    calls = mock_api(monkeypatch, coin="xyz:GOLD", collateral=collateral)
    with pytest.raises(ValueError, match="USDC"):
        fetch_dataset(network="testnet", coin="xyz:GOLD", interval="1h", start_ms=0, end_ms=2 * HOUR_MS)
    assert len(calls) == 1


@pytest.mark.parametrize("malformed", ["missing_collateral", "symbol", "delisted", "candle", "funding", "coverage"])
def test_qualified_source_rejects_bad_metadata_or_history(monkeypatch: pytest.MonkeyPatch, malformed: str) -> None:
    mock_api(monkeypatch, coin="xyz:GOLD", malformed=malformed)
    with pytest.raises(ValueError):
        fetch_dataset(network="testnet", coin="xyz:GOLD", interval="1h", start_ms=0, end_ms=2 * HOUR_MS)


@pytest.mark.parametrize("coin", ["xyz:", ":GOLD", "XYZ:GOLD", "xyz:gold", "xyz:GOLD:USD", "xy/z:GOLD", " BTC"])
def test_rejects_malformed_qualified_symbol_before_network(monkeypatch: pytest.MonkeyPatch, coin: str) -> None:
    calls = mock_api(monkeypatch)
    with pytest.raises(ValueError, match="coin"):
        fetch_dataset(network="testnet", coin=coin, interval="1h", start_ms=0, end_ms=2 * HOUR_MS)
    assert calls == []
