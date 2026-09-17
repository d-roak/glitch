"""Bounded read-only public WebSocket market capture."""

from __future__ import annotations

import gzip
import hashlib
import json
import os
import shutil
import time
from pathlib import Path

import websocket

from quant.tick_schema import parse_message
from quant.tick_transport import open_socket

ENDPOINT = "wss://api.hyperliquid.xyz/ws"
COINS = ("BTC", "ETH", "SOL", "HYPE", "xyz:GOLD", "xyz:CL", "xyz:XYZ100", "xyz:NVDA")
CHANNELS = ("bbo", "trades", "l2Book")
MAX_ATTEMPTS = 3
MAX_RAW_BYTES = 1024**3
MAX_DISK_BYTES = 512 * 1024**2
MIN_FREE_BYTES = 1024**3
MAX_MESSAGES = 2_000_000
CHUNK_SECONDS = 60
SOURCE = "https://hyperliquid.gitbook.io/hyperliquid-docs/for-developers/api/websocket/subscriptions"
CODE_FILES = ("ticks.py", "tick_schema.py", "tick_transport.py", "data.py")


def _json(value: object) -> bytes:
    return (json.dumps(value, separators=(",", ":"), sort_keys=True, allow_nan=False) + "\n").encode()


def _sha(path: Path) -> str:
    with path.open("rb") as handle:
        return hashlib.file_digest(handle, "sha256").hexdigest()


def _save(path: Path, value: object, *, progress: bool = False) -> None:
    temporary = path.with_suffix(".tmp") if progress else path
    with temporary.open("xb") as handle:
        handle.write(_json(value))
    if progress:
        os.replace(temporary, path)


class _Chunks:
    def __init__(self, output: Path) -> None:
        self.output = output
        self.stream: gzip.GzipFile | None = None
        self.opened = 0.0
        self.raw_bytes = 0
        self.records = 0
        self.paths: list[Path] = []
        self.checked_bytes = 0

    def record(self, value: object) -> None:
        raw = _json(value)
        if self.raw_bytes + len(raw) > MAX_RAW_BYTES or self.records >= MAX_MESSAGES:
            raise ValueError("Capture reached raw-byte or record limit")
        # Reserve worst-case compression expansion and a complete frame before writing.
        if self.raw_bytes - self.checked_bytes + len(raw) >= 1024**2:
            self.checkpoint()
        if self.stream is None or time.monotonic() - self.opened >= CHUNK_SECONDS:
            self.close()
            path = self.output / f"events-{len(self.paths):04d}.jsonl.gz"
            self.stream = gzip.GzipFile(filename=str(path), mode="xb", mtime=0)
            self.paths.append(path)
            self.opened = time.monotonic()
        self.stream.write(raw)
        self.raw_bytes += len(raw)
        self.records += 1

    def checkpoint(self) -> None:
        if self.stream is not None:
            self.stream.flush()
        self.checked_bytes = self.raw_bytes
        if sum(path.stat().st_size for path in self.paths) + 2 * 1024**2 >= MAX_DISK_BYTES:
            raise ValueError("Capture reached compressed disk limit")
        if shutil.disk_usage(self.output).free < MIN_FREE_BYTES:
            raise ValueError("Capture stopped to preserve 1 GiB free disk space")

    def close(self) -> None:
        if self.stream is not None:
            self.stream.close()
            self.stream = None


def capture_ticks(output: Path, *, seconds: int = 3600) -> dict[str, object]:
    """Capture a finite public stream; finalized captures are never overwritten."""
    if type(seconds) is not int or not 1 <= seconds <= 3600:
        raise ValueError("seconds must be an integer in [1, 3600]")
    if output.exists() or any(path.is_symlink() for path in (output, *output.parents)):
        raise ValueError("Capture requires a new output directory with no symlink components")
    output.mkdir(parents=True, exist_ok=False)
    declaration = {
        "schema_version": 1,
        "classification": "public_tick_capture_not_strategy_validation",
        "declared_at_ms": time.time_ns() // 1_000_000,
        "endpoint": ENDPOINT,
        "coins": COINS,
        "channels": CHANNELS,
        "book_fast": True,
        "book_levels": 5,
        "requested_seconds": seconds,
        "deadline_basis": "earlier_of_wall_and_monotonic",
        "max_connection_attempts": MAX_ATTEMPTS,
        "heartbeat_seconds": 20,
        "subscription_spacing_seconds": 0.1,
        "chunk_seconds": CHUNK_SECONDS,
        "max_raw_bytes": MAX_RAW_BYTES,
        "max_compressed_bytes": MAX_DISK_BYTES,
        "minimum_free_disk_bytes": MIN_FREE_BYTES,
        "max_records": MAX_MESSAGES,
        "disk_headroom_bytes": 2 * 1024**2,
        "frame_timeout": "per_read_not_absolute_deadline",
        "fragmented_frames": "rejected",
        "public_trade_users": "redacted_before_persistence",
        "snapshots_duplicates_gaps": "retained_for_explicit_offline_filtering",
        "source": SOURCE,
        "websocket_client_version": websocket.__version__,
        "code_sha256": {name: _sha(Path(__file__).with_name(name)) for name in CODE_FILES},
        "live_eligible": False,
    }
    _save(output / "declaration.json", declaration)
    (output / "source").mkdir()
    for name in CODE_FILES:
        with (output / "source" / name).open("xb") as handle:
            handle.write(Path(__file__).with_name(name).read_bytes())
    chunks = _Chunks(output)
    started = time.monotonic()
    started_wall_ns = time.time_ns()
    deadline = started + seconds
    counts: dict[str, int] = {}
    source_first: dict[str, int] = {}
    source_last: dict[str, int] = {}
    latest_receipts: dict[str, int] = {}
    trade_count = attempts = gaps = 0
    acknowledgements: set[tuple[str, str]] = set()
    reason = "duration_elapsed"
    finished = False

    def remaining() -> float:
        # macOS monotonic time can pause during suspension; neither clock may extend the budget.
        return min(deadline - time.monotonic(), seconds - (time.time_ns() - started_wall_ns) / 1e9)

    def progress(status: str) -> dict[str, object]:
        elapsed = time.monotonic() - started
        wall_elapsed = (time.time_ns() - started_wall_ns) / 1e9
        return {
            "status": status,
            "elapsed_seconds": round(elapsed, 3),
            "wall_elapsed_seconds": round(wall_elapsed, 3),
            "wall_minus_monotonic_seconds": round(wall_elapsed - elapsed, 3),
            "requested_seconds": seconds,
            "connection_attempts": attempts,
            "disconnects": gaps,
            "acknowledged_subscriptions": len(acknowledgements),
            "expected_subscriptions": len(COINS) * len(CHANNELS),
            "counts": dict(counts),
            "trade_events": trade_count,
            "source_first_ms": dict(source_first),
            "source_last_ms": dict(source_last),
            "latest_receipt_ms": dict(latest_receipts),
            "raw_bytes": chunks.raw_bytes,
            "records": chunks.records,
            "chunks": len(chunks.paths),
            "reason": reason,
            "live_eligible": False,
        }

    def record(kind: str, payload: object) -> None:
        chunks.record(
            {
                "kind": kind,
                "received_ms": time.time_ns() // 1_000_000,
                "monotonic_ns": time.monotonic_ns(),
                "connection": attempts,
                "payload": payload,
            }
        )

    try:
        chunks.checkpoint()
        _save(output / "progress.json", progress("connecting"), progress=True)
        while remaining() > 0 and attempts < MAX_ATTEMPTS:
            attempts += 1
            sock: websocket.WebSocket | None = None
            acknowledgements.clear()
            try:
                record("connection_attempt", {"attempt": attempts})
                sock = open_socket(timeout=min(10.0, max(0.1, remaining())))
                sock.settimeout(1)
                record("connected", {})
                for coin in COINS:
                    for channel in CHANNELS:
                        if remaining() <= 0:
                            break
                        subscription_request: dict[str, object] = {"type": channel, "coin": coin}
                        if channel == "l2Book":
                            subscription_request["fast"] = True
                        sock.send(_json({"method": "subscribe", "subscription": subscription_request}).decode())
                        time.sleep(min(0.1, max(0.0, remaining())))
                last_message = last_ping = last_checkpoint = subscribed = time.monotonic()
                while remaining() > 0:
                    now = time.monotonic()
                    if now - last_ping >= 20:
                        sock.send('{"method":"ping"}')
                        last_ping = now
                    if now - last_message > 45:
                        raise websocket.WebSocketConnectionClosedException("No messages or pong for 45 seconds")
                    if now - subscribed > 20 and len(acknowledgements) != len(COINS) * len(CHANNELS):
                        raise ValueError("Not every declared subscription was acknowledged within 20 seconds")
                    if now - last_checkpoint >= 5:
                        chunks.checkpoint()
                        _save(output / "progress.json", progress("capturing"), progress=True)
                        last_checkpoint = now
                    try:
                        raw = sock.recv()
                    except websocket.WebSocketTimeoutException:
                        continue
                    if raw == "":
                        raise websocket.WebSocketConnectionClosedException("Server closed the connection")
                    if not isinstance(raw, str):
                        raise ValueError("Expected a text WebSocket market message")
                    last_message = time.monotonic()
                    message = parse_message(raw, COINS)
                    if message.channel == "l2Book":
                        body = message.payload["data"]
                        assert isinstance(body, dict)
                        if body.get("fast") is not True:
                            raise ValueError("Received book does not match declared fast mode")
                    record("message", message.payload)
                    if message.channel == "subscriptionResponse":
                        ack = message.payload["data"]
                        assert isinstance(ack, dict)
                        subscription = ack["subscription"]
                        assert isinstance(subscription, dict)
                        if subscription["type"] == "l2Book" and subscription.get("fast") is not True:
                            raise ValueError("Book subscription did not acknowledge declared fast mode")
                        acknowledgements.add((str(subscription["type"]), str(subscription["coin"])))
                    if message.coin is not None and message.channel in CHANNELS:
                        key = f"{message.channel}:{message.coin}"
                        counts[key] = counts.get(key, 0) + 1
                        latest_receipts[key] = time.time_ns() // 1_000_000
                        if message.source_ms is not None:
                            source_first[key] = min(source_first.get(key, message.source_ms), message.source_ms)
                            source_last[key] = max(source_last.get(key, message.source_ms), message.source_ms)
                        trade_count += message.trade_count
                finished = True
                break
            except websocket.WebSocketBadStatusException as error:
                reason = f"WebSocket handshake refused: HTTP {error.status_code}; no retry"
                record("error", {"reason": reason})
                break
            except websocket.WebSocketException as error:
                gaps += 1
                reason = f"Transport interruption: {type(error).__name__}"
                record("disconnect", {"reason": reason})
            finally:
                if sock is not None:
                    sock.close(timeout=1)
            if remaining() > 0 and attempts < MAX_ATTEMPTS:
                pause = min(5 * 2 ** (attempts - 1), max(0.0, remaining()))
                _save(output / "progress.json", progress("backoff"), progress=True)
                time.sleep(pause)
        if finished:
            reason = "duration_elapsed"
        elif reason == "duration_elapsed":
            reason = "Connection budget or deadline exhausted before capture completed"
    except ValueError as error:
        reason = str(error)
    except OSError as error:
        reason = f"I/O failure: {type(error).__name__}; no retry"
    except KeyboardInterrupt:
        reason = "Operator interrupted capture"
    finally:
        chunks.close()
    required = {f"{channel}:{coin}" for channel in ("bbo", "l2Book") for coin in COINS}
    complete = finished and len(acknowledgements) == len(COINS) * len(CHANNELS) and required <= set(counts)
    if finished and not complete:
        reason = "Duration elapsed but declared subscriptions or ticker/book streams were missing"
    summary = progress("complete" if complete else "incomplete")
    summary.update(
        complete=complete,
        continuous_connection=complete and attempts == 1 and gaps == 0,
        ended_at_ms=time.time_ns() // 1_000_000,
        declaration_sha256=_sha(output / "declaration.json"),
        files={path.name: {"sha256": _sha(path), "bytes": path.stat().st_size} for path in chunks.paths},
    )
    if declaration["code_sha256"] != {name: _sha(Path(__file__).with_name(name)) for name in CODE_FILES}:
        summary.update(
            complete=False,
            continuous_connection=False,
            status="incomplete",
            reason="Capture code changed during collection",
        )
    _save(output / "summary.json", summary)
    _save(output / "progress.json", summary, progress=True)
    return summary
