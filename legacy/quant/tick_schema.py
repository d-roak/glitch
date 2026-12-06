"""Strict schemas for the public feeds captured by the tick collector."""

from __future__ import annotations

import json
from dataclasses import dataclass
from decimal import Decimal
from typing import cast

from quant.data import _decimal, _integer, _list, _object, _pairs

MAX_FRAME_BYTES = 1024 * 1024
MARKET_CHANNELS = ("bbo", "l2Book", "trades")


@dataclass(frozen=True)
class ParsedMessage:
    channel: str
    coin: str | None
    source_ms: int | None
    payload: dict[str, object]
    trade_count: int = 0


def _reject_constant(value: str) -> object:
    raise ValueError("JSON constants must be finite standard JSON values")


def _coin(value: object, coins: tuple[str, ...]) -> str:
    if not isinstance(value, str) or value not in coins:
        raise ValueError("coin must belong to the declared public market allowlist")
    return value


def _positive(value: object, name: str) -> Decimal:
    number = _decimal(value, name)
    if number <= 0:
        raise ValueError(f"{name} must be positive")
    return number


def _level(value: object) -> Decimal:
    level = _object(value, "px sz n")
    price = _positive(level["px"], "px")
    _positive(level["sz"], "sz")
    if _integer(level["n"], "n") < 1:
        raise ValueError("n must be at least 1")
    return price


def _quotes(channel: str, data: object, coins: tuple[str, ...]) -> tuple[str, int]:
    key = "bbo" if channel == "bbo" else "levels"
    has_fast = channel == "l2Book" and isinstance(data, dict) and "fast" in data
    body = _object(data, f"coin time {key}" + (" fast" if has_fast else ""))
    if has_fast and type(body["fast"]) is not bool:
        raise ValueError("book fast field must be boolean")
    max_levels = 5 if has_fast and body["fast"] is True else 20
    coin = _coin(body["coin"], coins)
    timestamp = _integer(body["time"], "time")
    sides = _list(body[key])
    if len(sides) != 2:
        raise ValueError("quotes must contain exactly two sides")
    if channel == "bbo":
        for value in sides:
            if value is not None:
                _level(value)
    else:
        for index, value in enumerate(sides):
            levels = _list(value)
            if len(levels) > max_levels:
                raise ValueError(f"book sides must contain at most {max_levels} levels")
            prices = [_level(level) for level in levels]
            if any(
                (left <= right if index == 0 else left >= right)
                for left, right in zip(prices, prices[1:], strict=False)
            ):
                raise ValueError("book levels must be strictly ordered best price first")
    # Crossed/locked quotes and empty sides are retained for downstream quality checks.
    return coin, timestamp


def _trades(data: object, coins: tuple[str, ...]) -> tuple[str | None, int | None, list[object]]:
    trades = _list(data)
    if len(trades) > 5000:
        raise ValueError("trade batches must contain at most 5000 trades")
    coin: str | None = None
    timestamp: int | None = None
    redacted: list[object] = []
    for value in trades:
        has_users = isinstance(value, dict) and "users" in value
        trade = _object(value, "coin side px sz hash time tid" + (" users" if has_users else ""))
        current_coin = _coin(trade["coin"], coins)
        if coin is not None and current_coin != coin:
            raise ValueError("a trade batch must contain only one coin")
        coin = current_coin
        # Public trade messages use bid/ask labels, unlike the order-entry buy/sell API.
        if trade["side"] not in ("B", "A"):
            raise ValueError("trade side must be B or A")
        _positive(trade["px"], "px")
        _positive(trade["sz"], "sz")
        if not isinstance(trade["hash"], str):
            raise ValueError("trade hash must be a string")
        current_time = _integer(trade["time"], "time")
        timestamp = current_time if timestamp is None else max(timestamp, current_time)
        _integer(trade["tid"], "tid")
        if has_users:
            users = _list(trade["users"])
            if len(users) != 2 or any(not isinstance(user, str) for user in users):
                raise ValueError("trade users must contain exactly two strings")
        redacted.append({key: item for key, item in trade.items() if key != "users"})
    return coin, timestamp, redacted


def parse_message(raw: str, coins: tuple[str, ...]) -> ParsedMessage:
    """Validate one frame and remove trader addresses before persistence.

    The collector separately checks acknowledged speed against its declaration.
    Exchange error text is intentionally excluded from exceptions and storage.
    """
    if (
        not isinstance(coins, tuple)
        or not coins
        or any(not isinstance(coin, str) or not coin for coin in coins)
        or len(set(coins)) != len(coins)
    ):
        raise ValueError("coins must be a nonempty tuple of unique symbols")
    if not isinstance(raw, str):
        raise ValueError("WebSocket frames must contain JSON text")
    try:
        encoded = raw.encode("utf-8")
    except UnicodeEncodeError as error:
        raise ValueError("WebSocket frames must contain valid UTF-8 text") from error
    if len(encoded) > MAX_FRAME_BYTES:
        raise ValueError("WebSocket frame exceeds 1 MiB limit")
    try:
        decoded = cast(object, json.loads(raw, object_pairs_hook=_pairs, parse_constant=_reject_constant))
    except (ValueError, RecursionError) as error:
        raise ValueError(
            "WebSocket frame must contain valid JSON with unique keys and finite standard JSON values"
        ) from error
    if not isinstance(decoded, dict):
        raise ValueError("WebSocket frame must contain a JSON object")
    channel = decoded.get("channel")
    if not isinstance(channel, str) or channel not in (*MARKET_CHANNELS, "subscriptionResponse", "pong", "error"):
        raise ValueError("channel must be bbo, l2Book, trades, subscriptionResponse, pong, or error")
    if channel == "pong":
        payload = _object(decoded, "channel data" if "data" in decoded else "channel")
        if "data" in payload and payload["data"] is not None and payload["data"] != {}:
            raise ValueError("pong data must be absent, null, or an empty object")
        return ParsedMessage(channel, None, None, payload)
    payload = _object(decoded, "channel data")
    if channel == "error":
        raise ValueError("Hyperliquid WebSocket server reported an error")
    if channel == "subscriptionResponse":
        body = _object(payload["data"], "method subscription")
        raw_subscription = body["subscription"]
        explicit_defaults = isinstance(raw_subscription, dict) and "nSigFigs" in raw_subscription
        subscription = _object(
            raw_subscription, "type coin nSigFigs mantissa fast" if explicit_defaults else "type coin"
        )
        if explicit_defaults and (
            subscription["type"] != "l2Book"
            or subscription["nSigFigs"] is not None
            or subscription["mantissa"] is not None
            or type(subscription["fast"]) is not bool
        ):
            raise ValueError("l2Book acknowledgement requires default precision and boolean fast mode")
        if body["method"] != "subscribe" or subscription["type"] not in MARKET_CHANNELS:
            raise ValueError("acknowledgement must match a public subscribe request")
        return ParsedMessage(channel, _coin(subscription["coin"], coins), None, payload)
    if channel == "trades":
        coin, timestamp, trades = _trades(payload["data"], coins)
        return ParsedMessage(channel, coin, timestamp, {"channel": channel, "data": trades}, len(trades))
    coin, source_ms = _quotes(channel, payload["data"], coins)
    return ParsedMessage(channel, coin, source_ms, payload)
