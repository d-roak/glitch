from __future__ import annotations

import gzip
import hashlib
import json
from pathlib import Path
from typing import cast

import pytest

from quant.tick_quality import iter_tick_records, summarize_ticks


def _encoded(value: object) -> bytes:
    return (json.dumps(value, sort_keys=True, allow_nan=False) + "\n").encode()


def _record(kind: str, payload: object, received: int = 1100, connection: int = 1) -> dict[str, object]:
    return {
        "kind": kind,
        "payload": payload,
        "received_ms": received,
        "monotonic_ns": received * 1_000_000,
        "connection": connection,
    }


def _quote(
    channel: str = "bbo", bid: str | None = "99", ask: str | None = "101", timestamp: int = 1050
) -> dict[str, object]:
    sides = [{"px": price, "sz": "1", "n": 1} if price is not None else None for price in (bid, ask)]
    data: dict[str, object] = {"coin": "BTC", "time": timestamp}
    if channel == "bbo":
        data["bbo"] = sides
    else:
        data["levels"] = [[side] if side else [] for side in sides]
    return {"channel": channel, "data": data}


def _trade(timestamp: int, tid: int = 1) -> dict[str, object]:
    return {"coin": "BTC", "side": "B", "px": "100", "sz": "1", "hash": "publichash", "time": timestamp, "tid": tid}


def _capture(path: Path, records: list[dict[str, object]]) -> Path:
    path.mkdir()
    source = path / "source"
    source.mkdir()
    code = source / "ticks.py"
    code.write_text("# frozen old source, intentionally different from current code\n")
    declaration: dict[str, object] = {
        "schema_version": 1,
        "classification": "public_tick_capture_not_strategy_validation",
        "declared_at_ms": 1000,
        "coins": ["BTC"],
        "channels": ["bbo", "l2Book", "trades"],
        "requested_seconds": 3600,
        "max_raw_bytes": 1024**3,
        "max_records": 2_000_000,
        "code_sha256": {"ticks.py": hashlib.sha256(code.read_bytes()).hexdigest()},
        "live_eligible": False,
    }
    declaration_raw = _encoded(declaration)
    (path / "declaration.json").write_bytes(declaration_raw)
    raw = b"".join(_encoded(record) for record in records)
    chunk = gzip.compress(raw, mtime=0)
    (path / "events-0000.jsonl.gz").write_bytes(chunk)
    summary: dict[str, object] = {
        "declaration_sha256": hashlib.sha256(declaration_raw).hexdigest(),
        "complete": True,
        "continuous_connection": True,
        "ended_at_ms": 3_601_000,
        "records": len(records),
        "raw_bytes": len(raw),
        "trade_events": 0,
        "files": {"events-0000.jsonl.gz": {"sha256": hashlib.sha256(chunk).hexdigest(), "bytes": len(chunk)}},
        "live_eligible": False,
    }
    summary["trade_events"] = sum(
        len(cast(list[object], payload["data"]))
        for record in records
        if record["kind"] == "message"
        and isinstance(payload := record["payload"], dict)
        and payload.get("channel") == "trades"
    )
    (path / "summary.json").write_bytes(_encoded(summary))
    return path


def _mutate(path: Path, **changes: object) -> None:
    value = cast(dict[str, object], json.loads(path.read_bytes()))
    path.write_bytes(_encoded({**value, **changes}))


def test_requires_a_finalized_capture(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="finalized"):
        summarize_ticks(tmp_path)


def test_rejects_changed_declaration(tmp_path: Path) -> None:
    capture = _capture(tmp_path / "capture", [])
    _mutate(capture / "declaration.json", declared_at_ms=0)
    with pytest.raises(ValueError, match="declaration.*hash"):
        summarize_ticks(capture)


@pytest.mark.parametrize("action", ["change", "delete"])
def test_rejects_tampered_or_missing_chunk(tmp_path: Path, action: str) -> None:
    capture = _capture(tmp_path / "capture", [])
    chunk = capture / "events-0000.jsonl.gz"
    if action == "delete":
        chunk.unlink()
    else:
        chunk.write_bytes(b"changed")
    with pytest.raises(ValueError):
        summarize_ticks(capture)


def test_accepts_archived_code_without_requiring_current_code_hash(tmp_path: Path) -> None:
    result = summarize_ticks(_capture(tmp_path / "capture", []))
    assert result["integrity_verified"] is True


def test_summarizes_spreads_empty_and_locked_crossed_quotes(tmp_path: Path) -> None:
    records = [
        _record("message", _quote(), 1100),
        _record("message", _quote(bid="100", ask="100", timestamp=1200), 1300),
        _record("message", _quote(bid="101", ask="99", timestamp=1500), 1700),
        _record("message", _quote(bid=None, timestamp=1600), 1800),
        _record("message", _quote("l2Book", bid=None), 1900),
    ]
    result = summarize_ticks(_capture(tmp_path / "capture", records))
    market = cast(dict[str, dict[str, object]], result["market"])
    bbo = market["bbo:BTC"]
    assert {
        key: bbo[key]
        for key in (
            "empty_quotes",
            "locked_quotes",
            "crossed_quotes",
            "spread_bps_min",
            "spread_bps_max",
            "spread_bps_mean",
            "max_receipt_gap_ms",
            "max_source_gap_ms",
        )
    } == {
        "empty_quotes": 1,
        "locked_quotes": 1,
        "crossed_quotes": 1,
        "spread_bps_min": "-200",
        "spread_bps_max": "200",
        "spread_bps_mean": "0",
        "max_receipt_gap_ms": 400,
        "max_source_gap_ms": 300,
    }


def test_trade_ids_are_unique_by_time_coin_and_tid_and_bootstrap_is_explicit(tmp_path: Path) -> None:
    trades = [_trade(900), _trade(900), _trade(1100), _trade(1100, 2)]
    records = [_record("message", {"channel": "trades", "data": trades})]
    market = cast(dict[str, dict[str, object]], summarize_ticks(_capture(tmp_path / "capture", records))["market"])
    assert {
        key: market["trades:BTC"][key]
        for key in (
            "unique_trades",
            "duplicate_trades",
            "bootstrap_trades",
            "unique_post_declaration_trades",
            "source_first_ms",
            "source_last_ms",
        )
    } == {
        "unique_trades": 3,
        "duplicate_trades": 1,
        "bootstrap_trades": 2,
        "unique_post_declaration_trades": 2,
        "source_first_ms": 900,
        "source_last_ms": 1100,
    }


def test_reports_connection_gap_intervals(tmp_path: Path) -> None:
    records = [
        _record("disconnect", {"reason": "Transport interruption"}, 1500),
        _record("connected", {}, 6500, 2),
    ]
    result = summarize_ticks(_capture(tmp_path / "capture", records))
    assert result["connection_gaps"] == [{"started_ms": 1500, "ended_ms": 6500, "duration_ms": 5000, "recovered": True}]


def test_reports_incomplete_capture_without_claiming_strategy_validation(tmp_path: Path) -> None:
    capture = _capture(tmp_path / "capture", [])
    _mutate(capture / "summary.json", complete=False, continuous_connection=False)
    result = summarize_ticks(capture)
    assert (result["capture_complete"], result["live_eligible"], result["strategy_validation"]) == (False, False, False)


def test_iterator_preserves_valid_records_without_writing(tmp_path: Path) -> None:
    records = [_record("message", _quote())]
    capture = _capture(tmp_path / "capture", records)
    before = {path: (path.read_bytes(), path.stat().st_mtime_ns) for path in capture.rglob("*") if path.is_file()}
    assert list(iter_tick_records(capture)) == records
    assert {path: (path.read_bytes(), path.stat().st_mtime_ns) for path in before} == before


@pytest.mark.parametrize("name", ["ticks.py", "additional.py"])
def test_rejects_modified_or_extra_archived_source(tmp_path: Path, name: str) -> None:
    capture = _capture(tmp_path / "capture", [])
    (capture / "source" / name).write_text("changed")
    with pytest.raises(ValueError, match="[Ss]ource"):
        summarize_ticks(capture)


def test_rejects_unlisted_chunk(tmp_path: Path) -> None:
    capture = _capture(tmp_path / "capture", [])
    (capture / "events-0001.jsonl.gz").write_bytes(gzip.compress(b""))
    with pytest.raises(ValueError, match="manifest"):
        summarize_ticks(capture)


@pytest.mark.parametrize("key", ["records", "raw_bytes", "trade_events"])
def test_rejects_inconsistent_final_totals(tmp_path: Path, key: str) -> None:
    capture = _capture(tmp_path / "capture", [_record("message", _quote())])
    _mutate(capture / "summary.json", **{key: 100_000})
    with pytest.raises(ValueError, match=key):
        list(iter_tick_records(capture))


@pytest.mark.parametrize(
    "record",
    [
        _record("unknown", {}),
        {**_record("connected", {}), "private": "unexpected"},
        _record("message", {"channel": "trades", "data": [{**_trade(1100), "users": ["buyer", "seller"]}]}),
        {**_record("connected", {}), "connection": 0},
        {**_record("connected", {}), "monotonic_ns": True},
        {**_record("connected", {}), "received_ms": -1},
        _record("connection_attempt", {"attempt": 2}),
        _record("disconnect", {"reason": 123}),
    ],
)
def test_rejects_invalid_persisted_records(tmp_path: Path, record: dict[str, object]) -> None:
    with pytest.raises(ValueError):
        summarize_ticks(_capture(tmp_path / "capture", [record]))


def test_rejects_monotonic_clock_regression(tmp_path: Path) -> None:
    records = [_record("connected", {}, 1200), _record("message", _quote(), 1100)]
    with pytest.raises(ValueError, match="monotonic"):
        summarize_ticks(_capture(tmp_path / "capture", records))


def test_wall_clock_and_source_regressions_are_reported_not_hidden(tmp_path: Path) -> None:
    records = [
        _record("message", _quote(timestamp=1300), 1200),
        {**_record("message", _quote(timestamp=1100), 1100), "monotonic_ns": 1300_000_000},
    ]
    market = cast(dict[str, dict[str, object]], summarize_ticks(_capture(tmp_path / "capture", records))["market"])
    assert (market["bbo:BTC"]["source_regressions"], market["bbo:BTC"]["receipt_regressions"]) == (1, 1)


def test_unrecovered_disconnect_has_no_fabricated_monotonic_duration(tmp_path: Path) -> None:
    records = [_record("disconnect", {"reason": "connection lost"}, 1200)]
    result = summarize_ticks(_capture(tmp_path / "capture", records))
    assert result["connection_gaps"] == [
        {"started_ms": 1200, "ended_ms": 3_601_000, "duration_ms": None, "recovered": False}
    ]


@pytest.mark.parametrize("literal", [b"NaN", b"Infinity", b"1e9999"])
def test_rejects_nonfinite_records_even_when_hash_matches(tmp_path: Path, literal: bytes) -> None:
    capture = _capture(tmp_path / "capture", [])
    raw = b'{"kind":"connected","received_ms":' + literal + b',"monotonic_ns":1,"connection":1,"payload":{}}\n'
    chunk = gzip.compress(raw)
    (capture / "events-0000.jsonl.gz").write_bytes(chunk)
    _mutate(
        capture / "summary.json",
        records=1,
        raw_bytes=len(raw),
        files={"events-0000.jsonl.gz": {"sha256": hashlib.sha256(chunk).hexdigest(), "bytes": len(chunk)}},
    )
    with pytest.raises(ValueError, match="invalid JSON"):
        summarize_ticks(capture)


def test_rejects_symlinked_source_directory(tmp_path: Path) -> None:
    capture = _capture(tmp_path / "capture", [])
    (capture / "source").rename(capture / "original-source")
    (capture / "source").symlink_to(capture / "original-source", target_is_directory=True)
    with pytest.raises(ValueError, match="symlink"):
        summarize_ticks(capture)


def test_rejects_prices_that_overflow_spread_arithmetic(tmp_path: Path) -> None:
    with pytest.raises(ValueError, match="arithmetic"):
        summarize_ticks(_capture(tmp_path / "capture", [_record("message", _quote(bid="1e999999", ask="2e999999"))]))


def test_rejects_gzip_bomb_at_declared_raw_limit(tmp_path: Path) -> None:
    capture = _capture(tmp_path / "capture", [_record("message", _quote())])
    _mutate(capture / "declaration.json", max_raw_bytes=10)
    _mutate(
        capture / "summary.json",
        declaration_sha256=hashlib.sha256((capture / "declaration.json").read_bytes()).hexdigest(),
    )
    with pytest.raises(ValueError, match="resource limits"):
        summarize_ticks(capture)


def test_quote_age_includes_future_exchange_timestamps_explicitly(tmp_path: Path) -> None:
    records = [
        _record("message", _quote(timestamp=1050), 1100),
        _record("message", _quote(timestamp=1400), 1300),
    ]
    market = cast(dict[str, dict[str, object]], summarize_ticks(_capture(tmp_path / "capture", records))["market"])
    assert {
        key: market["bbo:BTC"][key] for key in ("source_age_ms_mean", "source_age_ms_max", "source_future_count")
    } == {
        "source_age_ms_mean": "-25",
        "source_age_ms_max": 50,
        "source_future_count": 1,
    }


def test_rejects_invalid_compressed_payload_even_when_hash_matches(tmp_path: Path) -> None:
    capture = _capture(tmp_path / "capture", [])
    compressed = bytearray(gzip.compress(b"some data"))
    compressed[10] = 0xFF
    chunk = bytes(compressed)
    (capture / "events-0000.jsonl.gz").write_bytes(chunk)
    _mutate(
        capture / "summary.json",
        files={"events-0000.jsonl.gz": {"sha256": hashlib.sha256(chunk).hexdigest(), "bytes": len(chunk)}},
    )
    with pytest.raises(ValueError, match="gzip"):
        summarize_ticks(capture)
