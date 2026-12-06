"""Streaming, read-only quality checks for finalized public tick captures."""

from __future__ import annotations

import gzip
import hashlib
import json
import math
import re
import zlib
from collections.abc import Iterator
from dataclasses import dataclass, field
from decimal import Decimal, DecimalException
from pathlib import Path
from typing import cast

from quant.data import _integer, _list, _object, _pairs
from quant.tick_schema import MARKET_CHANNELS, MAX_FRAME_BYTES, ParsedMessage, parse_message


def _constant(value: str) -> object:
    raise ValueError("Nonfinite JSON values are not valid capture data")


def _float(value: str) -> float:
    number = float(value)
    if not math.isfinite(number):
        raise ValueError("Nonfinite JSON values are not valid capture data")
    return number


def _decode(raw: bytes) -> object:
    try:
        return cast(object, json.loads(raw, object_pairs_hook=_pairs, parse_constant=_constant, parse_float=_float))
    except (UnicodeDecodeError, ValueError, RecursionError) as error:
        raise ValueError("Capture contains invalid JSON") from error


def _mapping(value: object, name: str) -> dict[str, object]:
    if not isinstance(value, dict):
        raise ValueError(f"{name} must be an object")
    return cast(dict[str, object], value)


def _sha(path: Path) -> str:
    if path.is_symlink() or not path.is_file():
        raise ValueError("Manifest references a missing or symlinked file")
    with path.open("rb") as handle:
        return hashlib.file_digest(handle, "sha256").hexdigest()


def _digest(value: object) -> str:
    if not isinstance(value, str) or re.fullmatch(r"[0-9a-f]{64}", value) is None:
        raise ValueError("Expected a lowercase SHA256 digest")
    return value


def _json_file(path: Path) -> dict[str, object]:
    if path.is_symlink() or not path.is_file():
        raise ValueError("Expected finalized capture metadata without symlinks")
    with path.open("rb") as handle:
        raw = handle.read(MAX_FRAME_BYTES + 1)
    if len(raw) > MAX_FRAME_BYTES:
        raise ValueError("Capture metadata exceeds 1 MiB")
    return _mapping(_decode(raw), path.name)


@dataclass
class _Series:
    messages: int = 0
    events: int = 0
    source_first_ms: int | None = None
    source_last_ms: int | None = None
    receipt_first_ms: int | None = None
    receipt_last_ms: int | None = None
    max_receipt_gap_ms: int = 0
    max_source_gap_ms: int = 0
    source_regressions: int = 0
    receipt_regressions: int = 0
    source_age_samples: int = 0
    source_age_sum: int = 0
    source_age_max: int | None = None
    source_future_count: int = 0
    last_source: int | None = None
    last_receipt: int | None = None
    unique_trades: int = 0
    duplicate_trades: int = 0
    bootstrap_trades: int = 0
    unique_post_declaration_trades: int = 0
    empty_quotes: int = 0
    locked_quotes: int = 0
    crossed_quotes: int = 0
    spreads: int = 0
    spread_sum: Decimal = Decimal(0)
    spread_min: Decimal | None = None
    spread_max: Decimal | None = None
    seen: set[tuple[int, str, int]] = field(default_factory=set)

    def receipt(self, timestamp: int) -> None:
        self.messages += 1
        self.receipt_first_ms = timestamp if self.receipt_first_ms is None else min(self.receipt_first_ms, timestamp)
        self.receipt_last_ms = timestamp if self.receipt_last_ms is None else max(self.receipt_last_ms, timestamp)
        if self.last_receipt is not None:
            self.max_receipt_gap_ms = max(self.max_receipt_gap_ms, timestamp - self.last_receipt)
            self.receipt_regressions += int(timestamp < self.last_receipt)
        self.last_receipt = timestamp

    def source(self, timestamp: int) -> None:
        self.events += 1
        self.source_first_ms = timestamp if self.source_first_ms is None else min(self.source_first_ms, timestamp)
        self.source_last_ms = timestamp if self.source_last_ms is None else max(self.source_last_ms, timestamp)
        if self.last_source is not None:
            self.max_source_gap_ms = max(self.max_source_gap_ms, timestamp - self.last_source)
            self.source_regressions += int(timestamp < self.last_source)
        self.last_source = timestamp

    def result(self) -> dict[str, object]:
        return {
            "messages": self.messages,
            "events": self.events,
            "source_first_ms": self.source_first_ms,
            "source_last_ms": self.source_last_ms,
            "source_span_ms": None
            if self.source_first_ms is None
            else cast(int, self.source_last_ms) - self.source_first_ms,
            "receipt_first_ms": self.receipt_first_ms,
            "receipt_last_ms": self.receipt_last_ms,
            "max_receipt_gap_ms": self.max_receipt_gap_ms,
            "max_source_gap_ms": self.max_source_gap_ms,
            "source_regressions": self.source_regressions,
            "receipt_regressions": self.receipt_regressions,
            "source_age_ms_mean": str(Decimal(self.source_age_sum) / self.source_age_samples)
            if self.source_age_samples
            else None,
            "source_age_ms_max": self.source_age_max,
            "source_future_count": self.source_future_count,
            "unique_trades": self.unique_trades,
            "duplicate_trades": self.duplicate_trades,
            "bootstrap_trades": self.bootstrap_trades,
            "unique_post_declaration_trades": self.unique_post_declaration_trades,
            "empty_quotes": self.empty_quotes,
            "locked_quotes": self.locked_quotes,
            "crossed_quotes": self.crossed_quotes,
            "spread_samples": self.spreads,
            "spread_bps_mean": str(self.spread_sum / self.spreads) if self.spreads else None,
            "spread_bps_min": str(self.spread_min) if self.spreads else None,
            "spread_bps_max": str(self.spread_max) if self.spreads else None,
        }


def _market(series: _Series, message: ParsedMessage, declared_at: int) -> None:
    if message.channel == "trades":
        for item in _list(message.payload["data"]):
            trade = _mapping(item, "trade")
            timestamp = cast(int, trade["time"])
            identity = (timestamp, cast(str, trade["coin"]), cast(int, trade["tid"]))
            series.source(timestamp)
            series.bootstrap_trades += int(timestamp < declared_at)
            if identity in series.seen:
                series.duplicate_trades += 1
            else:
                series.seen.add(identity)
                series.unique_trades += 1
                series.unique_post_declaration_trades += int(timestamp >= declared_at)
        return
    body = _mapping(message.payload["data"], "quote")
    series.source(cast(int, body["time"]))
    age = cast(int, series.last_receipt) - cast(int, body["time"])
    series.source_age_samples += 1
    series.source_age_sum += age
    series.source_age_max = age if series.source_age_max is None else max(series.source_age_max, age)
    series.source_future_count += int(age < 0)
    sides = _list(body["bbo" if message.channel == "bbo" else "levels"])
    if message.channel == "l2Book":
        sides = [side[0] if (side := _list(value)) else None for value in sides]
    if any(side is None for side in sides):
        series.empty_quotes += 1
        return
    bid, ask = (Decimal(cast(str, _mapping(side, "level")["px"])) for side in sides)
    series.locked_quotes += int(bid == ask)
    series.crossed_quotes += int(bid > ask)
    if message.channel == "bbo":
        try:
            spread = (ask - bid) * 20_000 / (ask + bid)
        except DecimalException as error:
            raise ValueError("Capture prices exceed safe Decimal spread arithmetic") from error
        series.spreads += 1
        series.spread_sum += spread
        series.spread_min = spread if series.spread_min is None else min(series.spread_min, spread)
        series.spread_max = spread if series.spread_max is None else max(series.spread_max, spread)


def _metadata(capture: Path) -> tuple[dict[str, object], dict[str, object], tuple[str, ...], list[Path]]:
    if any(path.is_symlink() for path in (capture, *capture.parents)):
        raise ValueError("Capture paths must not contain symlink components")
    declaration = _json_file(capture / "declaration.json")
    summary = _json_file(capture / "summary.json")
    if _digest(summary.get("declaration_sha256")) != _sha(capture / "declaration.json"):
        raise ValueError("Capture declaration hash does not match summary")
    if type(declaration.get("schema_version")) is not int or declaration["schema_version"] != 1:
        raise ValueError("Expected capture schema_version 1")
    if declaration.get("classification") != "public_tick_capture_not_strategy_validation":
        raise ValueError("Expected a public tick capture declaration")
    if declaration.get("live_eligible") is not False or summary.get("live_eligible") is not False:
        raise ValueError("Public captures must not be live eligible")
    for key in ("complete", "continuous_connection"):
        if type(summary.get(key)) is not bool:
            raise ValueError(f"{key} must be a boolean")
    declared_at = _integer(declaration.get("declared_at_ms"), "declared_at_ms")
    if _integer(summary.get("ended_at_ms"), "ended_at_ms") < declared_at:
        raise ValueError("Capture end must not precede declaration")
    coins_list = _list(declaration.get("coins"))
    if not coins_list or any(not isinstance(coin, str) or not coin for coin in coins_list):
        raise ValueError("Expected declared public coin symbols")
    coins = tuple(cast(list[str], coins_list))
    if len(coins) != len(set(coins)):
        raise ValueError("Declared coin symbols must be unique")
    channels = _list(declaration.get("channels"))
    if len(channels) != len(MARKET_CHANNELS) or any(channel not in channels for channel in MARKET_CHANNELS):
        raise ValueError("Expected exactly bbo, l2Book, and trades capture channels")
    requested = _integer(declaration.get("requested_seconds"), "requested_seconds")
    if not 1 <= requested <= 3600:
        raise ValueError("Expected requested_seconds in [1, 3600]")
    for key, ceiling in (("max_raw_bytes", 1024**3), ("max_records", 2_000_000)):
        if not 1 <= _integer(declaration.get(key), key) <= ceiling:
            raise ValueError(f"{key} exceeds the bounded capture contract")
    archive = capture / "source"
    if archive.is_symlink() or not archive.is_dir():
        raise ValueError("Expected a source archive directory without symlinks")
    source_hashes = _mapping(declaration.get("code_sha256"), "code_sha256")
    if not source_hashes or len(source_hashes) > 32 or {path.name for path in archive.iterdir()} != set(source_hashes):
        raise ValueError("Source archive files must exactly match declaration")
    for name, digest in source_hashes.items():
        if re.fullmatch(r"[a-z][a-z0-9_]*\.py", name) is None:
            raise ValueError("Unsafe source archive filename")
        if (archive / name).stat().st_size > MAX_FRAME_BYTES:
            raise ValueError("Archived source exceeds 1 MiB limit")
        if _sha(archive / name) != _digest(digest):
            raise ValueError("Archived source hash differs from declaration")
    files = _mapping(summary.get("files"), "files")
    expected = [f"events-{index:04d}.jsonl.gz" for index in range(len(files))]
    if set(files) != set(expected) or {path.name for path in capture.glob("*.jsonl.gz")} != set(expected):
        raise ValueError("Capture chunk files must exactly match the contiguous manifest")
    paths: list[Path] = []
    compressed_bytes = 0
    for name in expected:
        item = _object(files[name], "sha256 bytes")
        path = capture / name
        if _sha(path) != _digest(item["sha256"]) or path.stat().st_size != _integer(item["bytes"], "bytes"):
            raise ValueError("Capture chunk hash or byte count does not match manifest")
        compressed_bytes += path.stat().st_size
        if compressed_bytes > 512 * 1024**2:
            raise ValueError("Capture exceeds the 512 MiB compressed byte limit")
        paths.append(path)
    return declaration, summary, coins, paths


def _records(
    declaration: dict[str, object], summary: dict[str, object], coins: tuple[str, ...], paths: list[Path]
) -> Iterator[dict[str, object]]:
    raw_bytes = records = trade_events = 0
    last_monotonic: int | None = None
    for path in paths:
        try:
            with gzip.open(path, "rb") as stream:
                while raw := stream.readline(MAX_FRAME_BYTES + 2049):
                    if len(raw) > MAX_FRAME_BYTES + 2048 or not raw.endswith(b"\n"):
                        raise ValueError("Capture record exceeds the bounded line size or lacks a newline")
                    raw_bytes += len(raw)
                    records += 1
                    if raw_bytes > cast(int, declaration["max_raw_bytes"]) or records > cast(
                        int, declaration["max_records"]
                    ):
                        raise ValueError("Capture records exceed declared resource limits")
                    record = _object(_decode(raw), "kind received_ms monotonic_ns connection payload")
                    _integer(record["received_ms"], "received_ms")
                    monotonic = _integer(record["monotonic_ns"], "monotonic_ns")
                    if last_monotonic is not None and monotonic < last_monotonic:
                        raise ValueError("Capture monotonic receipt timestamps must not decrease")
                    last_monotonic = monotonic
                    connection = _integer(record["connection"], "connection")
                    if not 1 <= connection <= 3:
                        raise ValueError("Capture connection must be in [1, 3]")
                    kind = record["kind"]
                    if kind == "message":
                        message = parse_message(
                            json.dumps(record["payload"], separators=(",", ":"), allow_nan=False), coins
                        )
                        if message.payload != record["payload"]:
                            raise ValueError("Captured public payload contains unredacted trader addresses")
                        trade_events += message.trade_count
                    elif kind == "connection_attempt":
                        payload = _object(record["payload"], "attempt")
                        if _integer(payload["attempt"], "attempt") != connection:
                            raise ValueError("Connection attempt must match the record connection")
                    elif kind == "connected":
                        _object(record["payload"], "")
                    elif kind in ("disconnect", "error"):
                        payload = _object(record["payload"], "reason")
                        if not isinstance(payload["reason"], str):
                            raise ValueError("Connection event reason must be a string")
                    else:
                        raise ValueError("Unknown capture record kind")
                    yield record
        except (OSError, EOFError, zlib.error) as error:
            raise ValueError("Capture chunk is not a complete valid gzip stream") from error
    for key, actual in (("records", records), ("raw_bytes", raw_bytes), ("trade_events", trade_events)):
        if _integer(summary.get(key), key) != actual:
            raise ValueError(f"Capture {key} differs from final summary")


def iter_tick_records(capture: Path) -> Iterator[dict[str, object]]:
    """Validate manifests then stream records; consume fully to verify final totals.

    No current-source hash comparison is made. Archived source is evidence, never executed.
    """
    declaration, summary, coins, paths = _metadata(capture)
    yield from _records(declaration, summary, coins, paths)


def summarize_ticks(capture: Path) -> dict[str, object]:
    """Inspect acquisition quality without inferring profitability or usable fills."""
    declaration, summary, coins, paths = _metadata(capture)
    declared_at = cast(int, declaration["declared_at_ms"])
    series = {f"{channel}:{coin}": _Series() for coin in coins for channel in MARKET_CHANNELS}
    gaps: list[dict[str, object]] = []
    gap_start: tuple[int, int] | None = None
    controls: dict[str, int] = {}
    for record in _records(declaration, summary, coins, paths):
        kind = cast(str, record["kind"])
        receipt = cast(int, record["received_ms"])
        monotonic = cast(int, record["monotonic_ns"])
        if kind == "disconnect" and gap_start is None:
            gap_start = receipt, monotonic
        if kind == "connected" and gap_start is not None:
            gaps.append(
                {
                    "started_ms": gap_start[0],
                    "ended_ms": receipt,
                    "duration_ms": (monotonic - gap_start[1]) // 1_000_000,
                    "recovered": True,
                }
            )
            gap_start = None
        if kind != "message":
            controls[kind] = controls.get(kind, 0) + 1
            continue
        parsed = parse_message(json.dumps(record["payload"], separators=(",", ":"), allow_nan=False), coins)
        if parsed.coin is None or parsed.channel not in MARKET_CHANNELS:
            controls[parsed.channel] = controls.get(parsed.channel, 0) + 1
            continue
        row = series[f"{parsed.channel}:{parsed.coin}"]
        row.receipt(receipt)
        _market(row, parsed, declared_at)
    if gap_start is not None:
        gaps.append(
            {"started_ms": gap_start[0], "ended_ms": summary["ended_at_ms"], "duration_ms": None, "recovered": False}
        )
    return {
        "schema_version": 1,
        "classification": "tick_acquisition_quality_not_strategy_validation",
        "declaration_sha256": _sha(capture / "declaration.json"),
        "summary_sha256": _sha(capture / "summary.json"),
        "integrity_verified": True,
        "declared_at_ms": declared_at,
        "coins": list(coins),
        "requested_seconds": declaration["requested_seconds"],
        "ended_at_ms": summary["ended_at_ms"],
        "capture_complete": summary["complete"],
        "continuous_connection": summary["continuous_connection"],
        "records": summary["records"],
        "raw_bytes": summary["raw_bytes"],
        "market": {key: row.result() for key, row in series.items()},
        "control_events": controls,
        "connection_gaps": gaps,
        "strategy_validation": False,
        "live_eligible": False,
        "limitations": [
            "Acquisition completion describes the timer and protocol, not market coverage or research usability.",
            "One hour is not evidence of consistent returns or an untouched strategy validation sample.",
            "Snapshots do not reveal queue position; no maker-fill or execution-profit inference is possible.",
            "Trade duplicates use the exact (time, coin, tid) key; bootstrap means time before declaration.",
            "Source and receipt gaps may reflect quiet markets, batching, outages, or clock differences.",
            "BBO spread statistics are message-weighted, include locked/crossed quotes, and are not execution costs.",
            "File hashes detect disagreement with local manifests; they are not exchange authentication.",
        ],
    }
