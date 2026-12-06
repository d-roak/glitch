from __future__ import annotations

import json

import pytest

from quant.tick_schema import MAX_FRAME_BYTES, parse_message

COINS = ("BTC", "xyz:GOLD")


def level(px: str = "100") -> dict[str, object]:
    return {"px": px, "sz": "1.5", "n": 2}


def trade(**changes: object) -> dict[str, object]:
    return {"coin": "BTC", "side": "B", "px": "100", "sz": "1", "hash": "0xabc", "time": 7, "tid": 8, **changes}


def message(channel: str, data: object) -> str:
    return json.dumps({"channel": channel, "data": data})


def test_rejects_private_channels() -> None:
    with pytest.raises(ValueError, match="channel"):
        parse_message('{"channel":"userFills","data":{}}', ("BTC",))


@pytest.mark.parametrize("raw", ["[]", "null", '"text"', "{", '{"channel":"pong","channel":"pong"}'])
def test_rejects_malformed_or_duplicate_json(raw: str) -> None:
    with pytest.raises(ValueError):
        parse_message(raw, COINS)


@pytest.mark.parametrize("constant", ["NaN", "Infinity", "-Infinity"])
def test_rejects_nonstandard_json_constants(constant: str) -> None:
    with pytest.raises(ValueError, match="finite standard"):
        parse_message('{"channel":"pong","data":' + constant + "}", COINS)


def test_rejects_oversized_utf8_frame() -> None:
    with pytest.raises(ValueError, match="1 MiB"):
        parse_message("é" * (MAX_FRAME_BYTES // 2 + 1), COINS)


def test_rejects_invalid_utf8_surrogate() -> None:
    with pytest.raises(ValueError, match="UTF-8"):
        parse_message("\ud800", COINS)


@pytest.mark.parametrize("coins", [(), ("BTC", "BTC"), ("",)])
def test_rejects_invalid_allowlist(coins: tuple[str, ...]) -> None:
    with pytest.raises(ValueError, match="unique symbols"):
        parse_message('{"channel":"pong"}', coins)


@pytest.mark.parametrize("raw", ['{"channel":"pong"}', message("pong", None), message("pong", {})])
def test_accepts_heartbeat_variants(raw: str) -> None:
    result = parse_message(raw, COINS)
    assert (result.channel, result.coin, result.source_ms, result.trade_count) == ("pong", None, None, 0)


@pytest.mark.parametrize("data", [[], "", 0, {"secret": "value"}])
def test_rejects_unexpected_pong_data(data: object) -> None:
    with pytest.raises(ValueError, match="pong data"):
        parse_message(message("pong", data), COINS)


@pytest.mark.parametrize("channel", ["bbo", "l2Book", "trades"])
def test_ack_matches_only_requested_public_subscription(channel: str) -> None:
    raw = message("subscriptionResponse", {"method": "subscribe", "subscription": {"type": channel, "coin": "BTC"}})
    assert parse_message(raw, COINS).coin == "BTC"


@pytest.mark.parametrize("fast", [False, True])
def test_accepts_observed_l2_ack_with_explicit_server_defaults(fast: bool) -> None:
    subscription = {"type": "l2Book", "coin": "BTC", "nSigFigs": None, "mantissa": None, "fast": fast}
    raw = message("subscriptionResponse", {"method": "subscribe", "subscription": subscription})
    assert parse_message(raw, COINS).coin == "BTC"


@pytest.mark.parametrize("field,value", [("nSigFigs", 5), ("mantissa", 5), ("fast", "true"), ("fast", 0)])
def test_rejects_changed_l2_ack_defaults(field: str, value: object) -> None:
    subscription = {"type": "l2Book", "coin": "BTC", "nSigFigs": None, "mantissa": None, "fast": False, field: value}
    with pytest.raises(ValueError):
        parse_message(message("subscriptionResponse", {"method": "subscribe", "subscription": subscription}), COINS)


@pytest.mark.parametrize(
    "data",
    [
        {"method": "unsubscribe", "subscription": {"type": "trades", "coin": "BTC"}},
        {"method": "subscribe", "subscription": {"type": "userFills", "coin": "BTC"}},
        {"method": "subscribe", "subscription": {"type": "bbo", "coin": "ETH"}},
        {"method": "subscribe", "subscription": {"type": "l2Book", "coin": "BTC", "fast": True}},
    ],
)
def test_rejects_wrong_acknowledgements(data: object) -> None:
    with pytest.raises(ValueError):
        parse_message(message("subscriptionResponse", data), COINS)


def test_server_errors_do_not_disclose_payload() -> None:
    with pytest.raises(ValueError) as error:
        parse_message(message("error", "do not persist this payload"), COINS)
    assert str(error.value) == "Hyperliquid WebSocket server reported an error"


@pytest.mark.parametrize("quotes", [[None, None], [level(), None], [None, level()], [level("101"), level("100")]])
def test_keeps_empty_and_crossed_bbo_for_quality_checks(quotes: list[object]) -> None:
    raw = message("bbo", {"coin": "xyz:GOLD", "time": 12, "bbo": quotes})
    parsed = parse_message(raw, COINS)
    assert (parsed.coin, parsed.source_ms, parsed.payload) == ("xyz:GOLD", 12, json.loads(raw))


@pytest.mark.parametrize("quotes", [[], [None], [None, None, None]])
def test_rejects_wrong_quote_side_count(quotes: list[object]) -> None:
    with pytest.raises(ValueError, match="exactly two"):
        parse_message(message("bbo", {"coin": "BTC", "time": 12, "bbo": quotes}), COINS)


@pytest.mark.parametrize("field,value", [("coin", "ETH"), ("time", -1), ("time", True), ("time", 1.5)])
def test_rejects_wrong_market_or_timestamp(field: str, value: object) -> None:
    body = {"coin": "BTC", "time": 12, "bbo": [level(), level("101")], field: value}
    with pytest.raises(ValueError):
        parse_message(message("bbo", body), COINS)


@pytest.mark.parametrize(
    "field,value",
    [("px", "0"), ("px", "NaN"), ("px", 100), ("sz", "-1"), ("sz", "Infinity"), ("n", 0), ("n", True)],
)
def test_rejects_invalid_level_values(field: str, value: object) -> None:
    bad_level = {**level(), field: value}
    with pytest.raises(ValueError):
        parse_message(message("bbo", {"coin": "BTC", "time": 12, "bbo": [bad_level, None]}), COINS)


def test_book_keeps_crossed_sorted_snapshot() -> None:
    raw = message("l2Book", {"coin": "BTC", "time": 3, "levels": [[level("101"), level("100")], [level("100")]]})
    assert parse_message(raw, COINS).payload == json.loads(raw)


def test_book_accepts_empty_sides() -> None:
    raw = message("l2Book", {"coin": "BTC", "time": 3, "levels": [[], []]})
    assert parse_message(raw, COINS).source_ms == 3


@pytest.mark.parametrize("fast", [True, False])
def test_accepts_observed_book_fast_field(fast: bool) -> None:
    raw = message("l2Book", {"coin": "BTC", "time": 3, "levels": [[level()], []], "fast": fast})
    assert parse_message(raw, COINS).source_ms == 3


@pytest.mark.parametrize("fast", [0, 1, "true", None])
def test_rejects_nonboolean_book_fast_field(fast: object) -> None:
    with pytest.raises(ValueError):
        parse_message(message("l2Book", {"coin": "BTC", "time": 3, "levels": [[], []], "fast": fast}), COINS)


def test_fast_book_rejects_six_levels() -> None:
    levels = [level(str(100 - index)) for index in range(6)]
    with pytest.raises(ValueError, match="5 levels"):
        parse_message(message("l2Book", {"coin": "BTC", "time": 3, "levels": [levels, []], "fast": True}), COINS)


@pytest.mark.parametrize(
    "sides", [[[level("100"), level("101")], []], [[], [level("101"), level("100")]], [[level(), level()], []]]
)
def test_rejects_disordered_or_duplicate_levels(sides: list[object]) -> None:
    with pytest.raises(ValueError, match="strictly ordered"):
        parse_message(message("l2Book", {"coin": "BTC", "time": 3, "levels": sides}), COINS)


def test_rejects_more_than_twenty_book_levels() -> None:
    with pytest.raises(ValueError, match="20 levels"):
        parse_message(message("l2Book", {"coin": "BTC", "time": 3, "levels": [[level()] * 21, []]}), COINS)


def test_trade_addresses_are_removed_without_losing_market_data() -> None:
    public = trade()
    result = parse_message(message("trades", [{**public, "users": ["buyer", "seller"]}]), COINS)
    assert result.payload == {"channel": "trades", "data": [public]}


def test_trade_batch_timestamp_is_maximum_not_last() -> None:
    result = parse_message(message("trades", [trade(time=8), trade(time=3)]), COINS)
    assert (result.coin, result.source_ms, result.trade_count) == ("BTC", 8, 2)


@pytest.mark.parametrize("side", ["B", "A"])
def test_accepts_observed_public_trade_bid_and_ask_side_labels(side: str) -> None:
    assert parse_message(message("trades", [trade(side=side)]), COINS).trade_count == 1


def test_duplicate_json_key_error_does_not_echo_untrusted_key() -> None:
    with pytest.raises(ValueError) as error:
        parse_message('{"private-payload":1,"private-payload":2}', COINS)
    assert "private-payload" not in str(error.value)


def test_empty_trade_batch_has_no_fabricated_market_or_time() -> None:
    result = parse_message(message("trades", []), COINS)
    assert (result.coin, result.source_ms, result.trade_count) == (None, None, 0)


@pytest.mark.parametrize(
    "changes",
    [
        {"side": "S"},
        {"side": []},
        {"hash": 3},
        {"px": "0"},
        {"sz": "0"},
        {"tid": True},
        {"tid": -1},
        {"time": False},
        {"coin": "ETH"},
        {"users": ["buyer"]},
        {"users": ["buyer", 1]},
        {"users": None},
        {"unknown": "value"},
    ],
)
def test_rejects_malformed_trades(changes: dict[str, object]) -> None:
    with pytest.raises(ValueError):
        parse_message(message("trades", [trade(**changes)]), COINS)


def test_rejects_mixed_market_trade_batches() -> None:
    with pytest.raises(ValueError, match="only one coin"):
        parse_message(message("trades", [trade(), trade(coin="xyz:GOLD")]), COINS)


def test_rejects_unbounded_trade_count() -> None:
    with pytest.raises(ValueError, match="5000 trades"):
        parse_message(message("trades", [trade()] * 5001), COINS)


@pytest.mark.parametrize(
    "raw",
    [
        '{"channel":"pong","unknown":0}',
        message("bbo", {"coin": "BTC", "time": 1, "bbo": [None, None], "unknown": 0}),
        message("bbo", {"coin": "BTC", "time": 1, "bbo": [{**level(), "unknown": 0}, None]}),
    ],
)
def test_rejects_unknown_fields_at_every_level(raw: str) -> None:
    with pytest.raises(ValueError, match="exactly these fields"):
        parse_message(raw, COINS)
