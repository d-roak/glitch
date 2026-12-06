from __future__ import annotations

import gzip
import hashlib
import json
from decimal import Decimal
from pathlib import Path
from typing import cast

import pytest

from quant.tick_probe import evaluate_ticks

COINS = ("BTC", "ETH", "SOL", "HYPE", "xyz:GOLD", "xyz:CL", "xyz:XYZ100", "xyz:NVDA")
START = 1_000_000


def encoded(value: object) -> bytes:
    return (json.dumps(value, sort_keys=True, allow_nan=False) + "\n").encode()


def record(offset: int, payload: object, *, kind: str = "message", connection: int = 1) -> dict[str, object]:
    return {
        "kind": kind,
        "payload": payload,
        "received_ms": START + offset,
        "monotonic_ns": offset * 1_000_000,
        "connection": connection,
    }


def quote(
    offset: int,
    *,
    bid: str = "99.9",
    ask: str = "100",
    bid_size: str = "4",
    ask_size: str = "1",
    coin: str = "BTC",
    source_offset: int | None = None,
    channel: str = "l2Book",
) -> dict[str, object]:
    sides = [{"px": bid, "sz": bid_size, "n": 1}, {"px": ask, "sz": ask_size, "n": 1}]
    return record(
        offset,
        {
            "channel": channel,
            "data": {
                "coin": coin,
                "time": START + (offset if source_offset is None else source_offset),
                "levels" if channel == "l2Book" else "bbo": [[side] for side in sides]
                if channel == "l2Book"
                else sides,
            },
        },
    )


def capture(path: Path, records: list[dict[str, object]], *, coins: tuple[str, ...] = COINS) -> Path:
    path.mkdir()
    source = path / "source"
    source.mkdir()
    code = source / "ticks.py"
    code.write_text("# immutable historical collector\n")
    declaration = {
        "schema_version": 1,
        "classification": "public_tick_capture_not_strategy_validation",
        "declared_at_ms": START,
        "coins": coins,
        "channels": ["bbo", "l2Book", "trades"],
        "requested_seconds": 3600,
        "max_raw_bytes": 1024**3,
        "max_records": 2_000_000,
        "code_sha256": {"ticks.py": hashlib.sha256(code.read_bytes()).hexdigest()},
        "live_eligible": False,
    }
    raw_declaration = encoded(declaration)
    (path / "declaration.json").write_bytes(raw_declaration)
    raw = b"".join(encoded(item) for item in records)
    chunk = gzip.compress(raw, mtime=0)
    (path / "events-0000.jsonl.gz").write_bytes(chunk)
    (path / "summary.json").write_bytes(
        encoded(
            {
                "declaration_sha256": hashlib.sha256(raw_declaration).hexdigest(),
                "complete": True,
                "continuous_connection": True,
                "ended_at_ms": START + 3_600_000,
                "records": len(records),
                "raw_bytes": len(raw),
                "trade_events": 0,
                "files": {"events-0000.jsonl.gz": {"sha256": hashlib.sha256(chunk).hexdigest(), "bytes": len(chunk)}},
                "live_eligible": False,
            }
        )
    )
    return path


def long_records(*, offset: int = 0, coin: str = "BTC") -> list[dict[str, object]]:
    records = [quote(offset + index * 1000, coin=coin) for index in range(31)]
    return [*records, quote(offset + 31_000, bid="101", ask="101.1", coin=coin)]


def market(result: dict[str, object], coin: str = "BTC") -> dict[str, object]:
    return cast(dict[str, dict[str, object]], result["markets"])[coin]


def observations(result: dict[str, object], coin: str = "BTC") -> list[dict[str, object]]:
    return cast(list[dict[str, object]], market(result, coin)["observations"])


def test_rejects_unfinalized_capture(tmp_path: Path) -> None:
    with pytest.raises(ValueError):
        evaluate_ticks(tmp_path)


def test_keeps_all_markets_and_six_bins_even_without_signals(tmp_path: Path) -> None:
    result = evaluate_ticks(capture(tmp_path / "capture", []))
    assert set(cast(dict[str, object], result["markets"])) == set(COINS)
    assert result["live_eligible"] is False
    assert result["strategy_validation"] is False
    for coin in COINS:
        entry = market(result, coin)
        assert entry["completed"] == 0
        assert entry["mean_gross_bps"] is None
        assert len(cast(list[object], entry["bins"])) == 6


def test_long_executable_markout_and_both_fixed_cost_stresses(tmp_path: Path) -> None:
    result = evaluate_ticks(capture(tmp_path / "capture", long_records()))
    outcome = observations(result)[0]
    assert (outcome["signal_ms"], outcome["entry_ms"], outcome["exit_ms"]) == (START, START + 1000, START + 31_000)
    assert (outcome["entry_price"], outcome["exit_price"], outcome["side"]) == ("100", "101", "long")
    assert tuple(Decimal(cast(str, outcome[name])) for name in ("gross_bps", "net_9bps", "net_18bps")) == (
        Decimal(100),
        Decimal(91),
        Decimal(82),
    )
    assert (outcome["entry_top_size"], outcome["exit_top_size"]) == ("1", "4")
    assert Decimal(cast(str, outcome["entry_top_notional"])) == 100
    assert Decimal(cast(str, outcome["exit_top_notional"])) == 404
    assert market(result)["signals"] == 1


def test_short_uses_bid_entry_ask_exit(tmp_path: Path) -> None:
    records = [quote(index * 1000, bid="100", ask="100.1", bid_size="1", ask_size="4") for index in range(31)]
    records.append(quote(31_000, bid="98.9", ask="99", bid_size="1", ask_size="4"))
    outcome = observations(evaluate_ticks(capture(tmp_path / "capture", records)))[0]
    assert (outcome["entry_price"], outcome["exit_price"], outcome["side"]) == ("100", "99", "short")
    assert Decimal(cast(str, outcome["gross_bps"])) == 100


def test_spread_cost_is_not_a_midprice_profit(tmp_path: Path) -> None:
    records = [quote(index * 1000, bid="99", ask="100") for index in range(32)]
    outcome = observations(evaluate_ticks(capture(tmp_path / "capture", records)))[0]
    assert Decimal(cast(str, outcome["gross_bps"])) == -100


def test_does_not_enter_before_delay_or_reuse_signal_quote(tmp_path: Path) -> None:
    records = [quote(0), quote(999), quote(1999)]
    records.extend(quote(index) for index in range(2999, 31_000, 1000))
    records.append(quote(31_999, bid="101", ask="101.1"))
    outcome = observations(evaluate_ticks(capture(tmp_path / "capture", records)))[0]
    assert outcome["entry_ms"] == START + 1999
    assert outcome["exit_ms"] == START + 31_999


def test_bbo_channel_does_not_generate_duplicate_signals(tmp_path: Path) -> None:
    result = evaluate_ticks(capture(tmp_path / "capture", [quote(index * 1000, channel="bbo") for index in range(32)]))
    assert market(result)["signals"] == 0


@pytest.mark.parametrize(
    "bid,ask,source", [("100", "100", 0), ("101", "100", 0), ("99", "100", -2001), ("99", "100", 1)]
)
def test_invalid_quotes_do_not_signal(tmp_path: Path, bid: str, ask: str, source: int) -> None:
    result = evaluate_ticks(capture(tmp_path / "capture", [quote(0, bid=bid, ask=ask, source_offset=source)]))
    assert market(result)["signals"] == 0
    assert market(result)["excluded_quotes"] == 1


def test_pending_and_active_tail_are_censored_not_zero_filled(tmp_path: Path) -> None:
    result = evaluate_ticks(capture(tmp_path / "capture", [quote(0), quote(0, coin="ETH"), quote(1000)]))
    assert (market(result)["censored_active"], market(result, "ETH")["censored_pending"]) == (1, 1)
    assert observations(result) == []


def test_quote_gap_cancels_active_observation(tmp_path: Path) -> None:
    records = [quote(0), quote(1000), quote(4001), *[quote(index) for index in range(5001, 32_002, 1000)]]
    result = evaluate_ticks(capture(tmp_path / "capture", records))
    assert observations(result) == []
    assert market(result)["censored_active"] == 2
    assert cast(dict[str, int], market(result)["cancellations"])["quote_gap"] == 1


def test_global_disconnect_cancels_all_assets(tmp_path: Path) -> None:
    records = [quote(0), quote(0, coin="ETH"), quote(1000), record(1500, {"reason": "gap"}, kind="disconnect")]
    result = evaluate_ticks(capture(tmp_path / "capture", records))
    assert cast(dict[str, int], market(result)["cancellations"])["disconnect"] == 1
    assert cast(dict[str, int], market(result, "ETH")["cancellations"])["disconnect"] == 1


def test_bins_are_chronological_by_signal_not_exit(tmp_path: Path) -> None:
    result = evaluate_ticks(capture(tmp_path / "capture", long_records(offset=599_000)))
    bins = cast(list[dict[str, object]], market(result)["bins"])
    assert [item["completed"] for item in bins] == [1, 0, 0, 0, 0, 0]


def test_completed_prefix_does_not_change_with_future_quotes(tmp_path: Path) -> None:
    prefix = long_records()
    before = evaluate_ticks(capture(tmp_path / "before", prefix))
    after = evaluate_ticks(capture(tmp_path / "after", prefix + long_records(offset=32_000)))
    assert observations(before) == observations(after)[:1]


def test_rejects_changed_chunk_before_any_result(tmp_path: Path) -> None:
    path = capture(tmp_path / "capture", long_records())
    (path / "events-0000.jsonl.gz").write_bytes(b"tampered")
    with pytest.raises(ValueError):
        evaluate_ticks(path)


def test_rejects_different_market_universe(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="eight|market|universe"):
        evaluate_ticks(capture(tmp_path / "capture", [], coins=("BTC",)))


@pytest.mark.parametrize("bid_size,ask_size", [("3.999", "1"), ("1", "3.999"), ("1", "1")])
def test_threshold_does_not_round_small_imbalances_up(tmp_path: Path, bid_size: str, ask_size: str) -> None:
    result = evaluate_ticks(capture(tmp_path / "capture", [quote(0, bid_size=bid_size, ask_size=ask_size)]))
    assert market(result)["signals"] == 0


def test_empty_quote_cancels_active_observation(tmp_path: Path) -> None:
    empty = record(2000, {"channel": "l2Book", "data": {"coin": "BTC", "time": START + 2000, "levels": [[], []]}})
    result = evaluate_ticks(capture(tmp_path / "capture", [quote(0), quote(1000), empty]))
    assert market(result)["censored_active"] == 1
    assert cast(dict[str, int], market(result)["cancellations"])["empty_quote"] == 1


def test_source_regression_cancels_active_observation(tmp_path: Path) -> None:
    result = evaluate_ticks(capture(tmp_path / "capture", [quote(0), quote(1000), quote(2000, source_offset=999)]))
    assert cast(dict[str, int], market(result)["cancellations"])["timestamp_regression"] == 1
    assert (market(result)["valid_quotes"], market(result)["excluded_quotes"]) == (2, 1)


def test_wall_clock_regression_cancels_all_pending_observations(tmp_path: Path) -> None:
    regressed = quote(500, coin="ETH")
    regressed["monotonic_ns"] = 2_000_000_000
    result = evaluate_ticks(capture(tmp_path / "capture", [quote(0), quote(1000), regressed]))
    assert cast(dict[str, int], market(result)["cancellations"])["receipt_regression"] == 1
    assert market(result, "ETH")["signals"] == 0


def test_connection_change_without_disconnect_still_cancels(tmp_path: Path) -> None:
    changed = quote(2000)
    changed["connection"] = 2
    result = evaluate_ticks(capture(tmp_path / "capture", [quote(0), quote(1000), changed]))
    assert cast(dict[str, int], market(result)["cancellations"])["connection_changed"] == 1


def test_exact_two_second_source_age_remains_eligible(tmp_path: Path) -> None:
    result = evaluate_ticks(capture(tmp_path / "capture", [quote(2000, source_offset=0)]))
    assert market(result)["signals"] == 1


def test_exact_two_second_quote_gap_remains_eligible(tmp_path: Path) -> None:
    records = [quote(index * 2000) for index in range(17)]
    outcome = observations(evaluate_ticks(capture(tmp_path / "capture", records)))[0]
    assert outcome["entry_ms"] == START + 2000
    assert outcome["exit_ms"] == START + 32_000


def test_first_available_exit_may_be_late_but_never_early(tmp_path: Path) -> None:
    records = [quote(index * 1000) for index in range(31)]
    records.extend([quote(30_999), quote(32_999)])
    outcome = observations(evaluate_ticks(capture(tmp_path / "capture", records)))[0]
    assert outcome["exit_ms"] == START + 32_999
    assert outcome["exit_lateness_ms"] == 1999


def test_source_gap_cancels_even_if_receipt_gap_is_small(tmp_path: Path) -> None:
    records = [quote(2000, source_offset=0), quote(3000, source_offset=3000)]
    result = evaluate_ticks(capture(tmp_path / "capture", records))
    assert market(result)["censored_pending"] == 1
    assert cast(dict[str, int], market(result)["cancellations"])["quote_gap"] == 1


def test_excludes_quotes_at_or_beyond_hour_boundary(tmp_path: Path) -> None:
    result = evaluate_ticks(capture(tmp_path / "capture", [quote(3_600_000)]))
    assert market(result)["signals"] == 0
    assert cast(dict[str, int], market(result)["exclusions"])["outside_declared_hour"] == 1


def test_partial_capture_is_diagnostic_not_silently_complete(tmp_path: Path) -> None:
    path = capture(tmp_path / "capture", long_records())
    summary_path = path / "summary.json"
    summary = cast(dict[str, object], json.loads(summary_path.read_bytes()))
    summary.update(complete=False, continuous_connection=False)
    summary_path.write_bytes(encoded(summary))
    result = evaluate_ticks(path)
    assert result["capture_complete"] is False
    assert result["continuous_connection"] is False
    assert market(result)["completed"] == 1


def test_reads_only_without_changing_capture_files(tmp_path: Path) -> None:
    path = capture(tmp_path / "capture", long_records())
    before = {item.relative_to(path): item.read_bytes() for item in path.rglob("*") if item.is_file()}
    evaluate_ticks(path)
    after = {item.relative_to(path): item.read_bytes() for item in path.rglob("*") if item.is_file()}
    assert before == after
