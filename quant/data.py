"""Read-only Hyperliquid data with explicit coverage and provenance."""

from __future__ import annotations

import json
import re
import time
from dataclasses import asdict, dataclass
from decimal import Decimal, InvalidOperation
from pathlib import Path
from typing import cast
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from quant.public_http import admit_request, defer_after_429

HOUR_MS = 3_600_000
INTERVAL_MS = {
    "1m": 60_000,
    "3m": 180_000,
    "5m": 300_000,
    "15m": 900_000,
    "30m": 1_800_000,
    "1h": HOUR_MS,
    "2h": 2 * HOUR_MS,
    "4h": 4 * HOUR_MS,
    "8h": 8 * HOUR_MS,
    "12h": 12 * HOUR_MS,
    "1d": 24 * HOUR_MS,
}
ENDPOINTS = {"mainnet": "https://api.hyperliquid.xyz/info", "testnet": "https://api.hyperliquid-testnet.xyz/info"}
MAX_BYTES = 16 * 1024 * 1024


@dataclass(frozen=True)
class Candle:
    start_ms: int
    end_ms: int
    open: Decimal
    high: Decimal
    low: Decimal
    close: Decimal
    volume: Decimal
    trades: int


@dataclass(frozen=True)
class Funding:
    time_ms: int
    rate: Decimal
    premium: Decimal


@dataclass(frozen=True)
class Dataset:
    network: str
    coin: str
    interval: str
    start_ms: int
    end_ms: int
    fetched_at_ms: int
    candles: tuple[Candle, ...]
    funding: tuple[Funding, ...]


def _integer(value: object, name: str) -> int:
    if type(value) is not int or value < 0:
        raise ValueError(f"{name} must be a nonnegative integer")
    return value


def _decimal(value: object, name: str) -> Decimal:
    if not isinstance(value, (str, Decimal)):
        raise ValueError(f"{name} must be a decimal string")
    try:
        result = Decimal(value)
    except InvalidOperation as error:
        raise ValueError(f"{name} must be a finite decimal") from error
    if not result.is_finite():
        raise ValueError(f"{name} must be a finite decimal")
    return result


def _object(value: object, keys: str) -> dict[str, object]:
    if not isinstance(value, dict) or set(value) != set(keys.split()):
        raise ValueError(f"Expected object with exactly these fields: {keys}")
    return cast(dict[str, object], value)


def _list(value: object) -> list[object]:
    if not isinstance(value, list):
        raise ValueError("Expected an array")
    return cast(list[object], value)


def _window(network: str, coin: str, interval: str, start_ms: int, end_ms: int, now_ms: int) -> int:
    if network not in ENDPOINTS:
        raise ValueError("network must be mainnet or testnet")
    symbol_pattern = r"(?:[A-Za-z0-9][A-Za-z0-9._-]{0,31}|[a-z][a-z0-9]{0,31}:[A-Z0-9][A-Z0-9._-]{0,31})"
    if not isinstance(coin, str) or re.fullmatch(symbol_pattern, coin) is None:
        raise ValueError("coin must be a native symbol such as BTC or a qualified research symbol such as xyz:GOLD")
    if interval not in INTERVAL_MS:
        raise ValueError(f"interval must be one of: {', '.join(INTERVAL_MS)}")
    step = INTERVAL_MS[interval]
    for name, value in (("start_ms", start_ms), ("end_ms", end_ms), ("fetched_at_ms", now_ms)):
        _integer(value, name)
    if start_ms >= end_ms or end_ms > now_ms:
        raise ValueError("Expected a nonempty, closed historical window")
    if any(value % step or value % HOUR_MS for value in (start_ms, end_ms)):
        raise ValueError("Window boundaries must align to UTC hours and candle intervals")
    if (end_ms - start_ms) // step > 5000:
        raise ValueError("Hyperliquid only exposes the most recent 5000 candles")
    return step


def validate_dataset(dataset: Dataset) -> None:
    step = _window(
        dataset.network, dataset.coin, dataset.interval, dataset.start_ms, dataset.end_ms, dataset.fetched_at_ms
    )
    expected = range(dataset.start_ms, dataset.end_ms, step)
    if len(dataset.candles) != len(expected):
        raise ValueError("Incomplete candle coverage")
    for candle, start in zip(dataset.candles, expected, strict=True):
        if _integer(candle.start_ms, "start_ms") != start or _integer(candle.end_ms, "end_ms") != start + step:
            raise ValueError("Candle gap, duplicate, disorder, or incorrect interval")
        prices = [_decimal(value, "price") for value in (candle.open, candle.high, candle.low, candle.close)]
        if (
            min(prices) <= 0
            or candle.low > min(candle.open, candle.close)
            or candle.high < max(candle.open, candle.close)
        ):
            raise ValueError("Expected positive consistent OHLC prices")
        if _decimal(candle.volume, "volume") < 0:
            raise ValueError("volume must be nonnegative")
        _integer(candle.trades, "trades")
    hours = range(dataset.start_ms, dataset.end_ms, HOUR_MS)
    if len(dataset.funding) != len(hours):
        raise ValueError("Incomplete hourly funding coverage")
    for funding, hour in zip(dataset.funding, hours, strict=True):
        timestamp = _integer(funding.time_ms, "time_ms")
        if timestamp // HOUR_MS * HOUR_MS != hour:
            raise ValueError("Funding gap, duplicate, or disorder")
        _decimal(funding.rate, "rate")
        _decimal(funding.premium, "premium")


def _pairs(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"Duplicate JSON key: {key}")
        result[key] = value
    return result


def _decode(raw: bytes) -> object:
    if len(raw) > MAX_BYTES:
        raise ValueError("JSON exceeds 16 MiB limit")
    return cast(object, json.loads(raw, object_pairs_hook=_pairs))


def _post(network: str, payload: dict[str, object]) -> object:
    if network not in ENDPOINTS:
        raise ValueError("network must be mainnet or testnet")
    request = Request(
        ENDPOINTS[network],
        data=json.dumps(payload).encode(),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    # Only public info requests are retried. Signed exchange actions never use this client.
    for attempt in range(3):
        admit_request(payload)
        try:
            with urlopen(request, timeout=20) as response:
                return _decode(response.read(MAX_BYTES + 1))
        except HTTPError as error:
            if error.code != 429:
                raise
            try:
                retry = defer_after_429(error, attempt=attempt)
            finally:
                error.close()
            if not retry:
                raise
    raise RuntimeError("Unreachable public request retry state")


def fetch_dataset(*, network: str, coin: str, interval: str, start_ms: int, end_ms: int) -> Dataset:
    now_ms = time.time_ns() // 1_000_000
    _window(network, coin, interval, start_ms, end_ms, now_ms)
    metadata_request: dict[str, object] = {"type": "meta"}
    if ":" in coin:
        metadata_request["dex"] = coin.split(":", 1)[0]
    meta = _post(network, metadata_request)
    if not isinstance(meta, dict) or not isinstance(meta.get("universe"), list):
        raise ValueError("Malformed perpetual metadata")
    if ":" in coin and (type(meta.get("collateralToken")) is not int or meta["collateralToken"] != 0):
        raise ValueError("Qualified research markets require verified USDC collateral (collateralToken 0)")
    if not any(
        isinstance(asset, dict) and asset.get("name") == coin and not asset.get("isDelisted", False)
        for asset in meta["universe"]
    ):
        raise ValueError(f"{coin} is not an active perpetual on {network}")
    raw = _list(
        _post(
            network,
            {
                "type": "candleSnapshot",
                "req": {"coin": coin, "interval": interval, "startTime": start_ms, "endTime": end_ms - 1},
            },
        )
    )
    candles: list[Candle] = []
    for value in raw:
        row = _object(value, "t T s i o h l c v n")
        if row["s"] != coin or row["i"] != interval:
            raise ValueError("Candle symbol or interval mismatch")
        candles.append(
            Candle(
                _integer(row["t"], "t"),
                _integer(row["T"], "T") + 1,
                _decimal(row["o"], "o"),
                _decimal(row["h"], "h"),
                _decimal(row["l"], "l"),
                _decimal(row["c"], "c"),
                _decimal(row["v"], "v"),
                _integer(row["n"], "n"),
            )
        )
    funding: list[Funding] = []
    cursor = start_ms
    # Fixed windows bound requests independently of undocumented response caps.
    for _ in range(256):
        if cursor >= end_ms:
            break
        page_end = min(end_ms - 1, cursor + 500 * HOUR_MS - 1)
        page = _list(_post(network, {"type": "fundingHistory", "coin": coin, "startTime": cursor, "endTime": page_end}))
        if not page:
            raise ValueError("Incomplete hourly funding coverage")
        previous = cursor - 1
        for value in page:
            row = _object(value, "coin fundingRate premium time")
            timestamp = _integer(row["time"], "time")
            if row["coin"] != coin or timestamp <= previous or timestamp > page_end:
                raise ValueError("Funding symbol, ordering, or requested window mismatch")
            funding.append(
                Funding(timestamp, _decimal(row["fundingRate"], "fundingRate"), _decimal(row["premium"], "premium"))
            )
            previous = timestamp
        # Once this hour is present, there can be no second legitimate settlement in it.
        cursor = (previous // HOUR_MS + 1) * HOUR_MS
    if cursor < end_ms:
        raise ValueError("Funding pagination exceeded 256 requests")
    dataset = Dataset(network, coin, interval, start_ms, end_ms, now_ms, tuple(candles), tuple(funding))
    validate_dataset(dataset)
    return dataset


def save_dataset(dataset: Dataset, path: Path) -> None:
    validate_dataset(dataset)
    value = {"schema_version": 1, "source": ENDPOINTS[dataset.network], **asdict(dataset)}
    # Exclusive creation protects the provenance of an existing experiment.
    with path.open("x", encoding="utf-8") as handle:
        handle.write(json.dumps(value, default=str, indent=2) + "\n")


def load_dataset(path: Path) -> Dataset:
    with path.open("rb") as handle:
        return decode_dataset(handle.read(MAX_BYTES + 1))


def decode_dataset(content: bytes) -> Dataset:
    row = _object(
        _decode(content),
        "schema_version source network coin interval start_ms end_ms fetched_at_ms candles funding",
    )
    if type(row["schema_version"]) is not int or row["schema_version"] != 1:
        raise ValueError("schema_version must be 1")
    for key in ("network", "coin", "interval"):
        if not isinstance(row[key], str):
            raise ValueError(f"{key} must be a string")
    network = cast(str, row["network"])
    if network not in ENDPOINTS or row["source"] != ENDPOINTS[network]:
        raise ValueError("Source must match the selected Hyperliquid network")
    candles: list[Candle] = []
    for value in _list(row["candles"]):
        item = _object(value, "start_ms end_ms open high low close volume trades")
        candles.append(
            Candle(
                _integer(item["start_ms"], "start_ms"),
                _integer(item["end_ms"], "end_ms"),
                _decimal(item["open"], "open"),
                _decimal(item["high"], "high"),
                _decimal(item["low"], "low"),
                _decimal(item["close"], "close"),
                _decimal(item["volume"], "volume"),
                _integer(item["trades"], "trades"),
            )
        )
    funding: list[Funding] = []
    for value in _list(row["funding"]):
        item = _object(value, "time_ms rate premium")
        funding.append(
            Funding(
                _integer(item["time_ms"], "time_ms"),
                _decimal(item["rate"], "rate"),
                _decimal(item["premium"], "premium"),
            )
        )
    dataset = Dataset(
        network,
        cast(str, row["coin"]),
        cast(str, row["interval"]),
        _integer(row["start_ms"], "start_ms"),
        _integer(row["end_ms"], "end_ms"),
        _integer(row["fetched_at_ms"], "fetched_at_ms"),
        tuple(candles),
        tuple(funding),
    )
    validate_dataset(dataset)
    return dataset
