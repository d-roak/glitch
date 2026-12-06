from __future__ import annotations

import gzip
import json
import time
from pathlib import Path

import pytest
import websocket

from quant import ticks
from quant.ticks import capture_ticks


@pytest.mark.parametrize("seconds", [0, -1, 3601, True, 1.5])
def test_capture_rejects_invalid_duration_without_creating_output(tmp_path: Path, seconds: object) -> None:
    output = tmp_path / "capture"
    with pytest.raises(ValueError, match="seconds"):
        capture_ticks(output, seconds=seconds)  # type: ignore[arg-type]
    assert not output.exists()


def test_capture_refuses_existing_directory_without_modification(tmp_path: Path) -> None:
    sentinel = tmp_path / "keep"
    sentinel.write_text("unchanged")
    with pytest.raises(ValueError, match="new"):
        capture_ticks(tmp_path, seconds=1)
    assert sentinel.read_text() == "unchanged"


class Clock:
    now = 0.0

    def advance(self, seconds: float) -> None:
        self.now += seconds


class Socket:
    def __init__(self, clock: Clock, *, acknowledge: bool = True) -> None:
        self.clock = clock
        self.queue: list[str] = []
        self.sent: list[dict[str, object]] = []
        self.closed = False
        self.acknowledge = acknowledge

    def settimeout(self, timeout: float) -> None:
        assert timeout == 1

    def send(self, raw: str) -> None:
        message = json.loads(raw)
        self.sent.append(message)
        if message["method"] == "ping":
            self.queue.append('{"channel":"pong"}')
            return
        subscription = message["subscription"]
        coin, channel = subscription["coin"], subscription["type"]
        if self.acknowledge:
            acknowledged = {**message, "subscription": {**subscription}}
            if channel == "l2Book":
                acknowledged["subscription"].update(nSigFigs=None, mantissa=None)
            self.queue.append(json.dumps({"channel": "subscriptionResponse", "data": acknowledged}))
        bid = {"px": "100", "sz": "2", "n": 1}
        ask = {"px": "101", "sz": "1", "n": 1}
        if channel == "trades":
            data: object = [
                {
                    "coin": coin,
                    "side": "B",
                    "px": "101",
                    "sz": "1",
                    "hash": "abc",
                    "time": 1000,
                    "tid": 1,
                    "users": ["private-buyer", "private-seller"],
                }
            ]
        else:
            data = {
                "coin": coin,
                "time": 1000,
                "bbo" if channel == "bbo" else "levels": [bid, ask] if channel == "bbo" else [[bid], [ask]],
            }
            if channel == "l2Book":
                assert isinstance(data, dict)
                data["fast"] = True
        self.queue.append(json.dumps({"channel": channel, "data": data}))

    def recv(self) -> str:
        self.clock.advance(0.01 if self.queue else 1)
        if self.queue:
            return self.queue.pop(0)
        raise websocket.WebSocketTimeoutException()

    def close(self, timeout: float) -> None:
        self.closed = True


@pytest.fixture
def clock(monkeypatch: pytest.MonkeyPatch) -> Clock:
    value = Clock()
    monkeypatch.setattr(time, "monotonic", lambda: value.now)
    monkeypatch.setattr(time, "monotonic_ns", lambda: int(value.now * 1e9))
    monkeypatch.setattr(time, "time_ns", lambda: int((1700000000 + value.now) * 1e9))
    monkeypatch.setattr(time, "sleep", value.advance)
    return value


def test_complete_capture_redacts_traders_and_keeps_hashes(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, clock: Clock
) -> None:
    socket = Socket(clock)
    monkeypatch.setattr(ticks, "open_socket", lambda **kwargs: socket)
    result = capture_ticks(tmp_path / "ticks", seconds=70)
    assert result["complete"] is True
    assert result["continuous_connection"] is True
    assert result["acknowledged_subscriptions"] == 24
    assert result["trade_events"] == 8
    assert result["chunks"] == 2
    assert socket.closed
    assert sum(message["method"] == "subscribe" for message in socket.sent) == 24
    books = [
        message["subscription"]
        for message in socket.sent
        if message["method"] == "subscribe"
        and isinstance(message["subscription"], dict)
        and message["subscription"]["type"] == "l2Book"
    ]
    assert all(isinstance(book, dict) and book["fast"] is True for book in books)
    assert sum(message["method"] == "ping" for message in socket.sent) >= 3
    files = result["files"]
    assert isinstance(files, dict)
    for name, metadata in files.items():
        path = tmp_path / "ticks" / name
        assert metadata["sha256"] == ticks._sha(path)
        with gzip.open(path, "rt") as handle:
            content = handle.read()
        assert "private-buyer" not in content
        assert '"users"' not in content
    assert json.loads((tmp_path / "ticks" / "progress.json").read_text()) == result
    assert result["declaration_sha256"] == ticks._sha(tmp_path / "ticks" / "declaration.json")
    declaration = json.loads((tmp_path / "ticks" / "declaration.json").read_text())
    for name, digest in declaration["code_sha256"].items():
        assert ticks._sha(tmp_path / "ticks" / "source" / name) == digest


def test_http_rate_limit_is_not_retried(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, clock: Clock) -> None:
    calls = 0

    def refuse(**kwargs: object) -> Socket:
        nonlocal calls
        calls += 1
        raise websocket.WebSocketBadStatusException("private response", status_code=429)

    monkeypatch.setattr(ticks, "open_socket", refuse)
    result = capture_ticks(tmp_path / "ticks", seconds=60)
    assert calls == 1
    assert result["complete"] is False
    assert "429" in str(result["reason"])
    assert "private response" not in json.dumps(result)


def test_transport_retries_are_bounded(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, clock: Clock) -> None:
    def fail(**kwargs: object) -> Socket:
        raise websocket.WebSocketConnectionClosedException()

    monkeypatch.setattr(ticks, "open_socket", fail)
    result = capture_ticks(tmp_path / "ticks", seconds=60)
    assert result["connection_attempts"] == 3
    assert result["disconnects"] == 3
    assert result["complete"] is False


@pytest.mark.parametrize("fault", ["server", "malformed", "binary", "interrupt", "io"])
def test_failed_capture_closes_and_finalizes(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, clock: Clock, fault: str
) -> None:
    socket = Socket(clock)

    def receive() -> str | bytes:
        if fault == "interrupt":
            raise KeyboardInterrupt()
        if fault == "io":
            raise OSError("sensitive payload")
        responses: dict[str, str | bytes] = {
            "server": '{"channel":"error","data":"sensitive payload"}',
            "malformed": "{",
            "binary": b"bytes",
        }
        return responses[fault]

    monkeypatch.setattr(socket, "recv", receive)
    monkeypatch.setattr(ticks, "open_socket", lambda **kwargs: socket)
    result = capture_ticks(tmp_path / "ticks", seconds=60)
    assert result["complete"] is False
    assert result["connection_attempts"] == 1
    assert "sensitive payload" not in json.dumps(result)
    assert socket.closed
    with gzip.open(tmp_path / "ticks" / "events-0000.jsonl.gz", "rt") as handle:
        assert handle.read()


def test_missing_acknowledgements_stop_capture(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, clock: Clock) -> None:
    socket = Socket(clock, acknowledge=False)
    monkeypatch.setattr(ticks, "open_socket", lambda **kwargs: socket)
    result = capture_ticks(tmp_path / "ticks", seconds=60)
    assert "acknowledged" in str(result["reason"])
    assert result["connection_attempts"] == 1


@pytest.mark.parametrize("limit", ["MAX_RAW_BYTES", "MAX_MESSAGES", "MAX_DISK_BYTES"])
def test_storage_limits_stop_capture(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, clock: Clock, limit: str) -> None:
    monkeypatch.setattr(ticks, limit, 1)
    monkeypatch.setattr(ticks, "open_socket", lambda **kwargs: Socket(clock))
    result = capture_ticks(tmp_path / "ticks", seconds=60)
    assert result["complete"] is False
    assert "limit" in str(result["reason"])


def test_symlink_output_is_rejected(tmp_path: Path) -> None:
    link = tmp_path / "link"
    link.symlink_to(tmp_path, target_is_directory=True)
    with pytest.raises(ValueError, match="symlink"):
        capture_ticks(link / "capture")


def test_low_disk_stops_before_network(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, clock: Clock) -> None:
    monkeypatch.setattr(ticks, "MIN_FREE_BYTES", 2**100)
    monkeypatch.setattr(ticks, "open_socket", lambda **kwargs: pytest.fail("Network reached with insufficient disk"))
    result = capture_ticks(tmp_path / "ticks", seconds=60)
    assert result["connection_attempts"] == 0
    assert result["complete"] is False
    assert "disk" in str(result["reason"])


def test_missing_stream_never_reports_complete(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, clock: Clock) -> None:
    socket = Socket(clock)
    original = socket.recv

    def receive() -> str:
        raw = original()
        if json.loads(raw)["channel"] == "l2Book":
            return '{"channel":"pong"}'
        return raw

    monkeypatch.setattr(socket, "recv", receive)
    monkeypatch.setattr(ticks, "open_socket", lambda **kwargs: socket)
    result = capture_ticks(tmp_path / "ticks", seconds=30)
    assert result["complete"] is False
    assert "missing" in str(result["reason"])


def test_code_change_invalidates_both_completion_flags(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, clock: Clock
) -> None:
    socket = Socket(clock)
    monkeypatch.setattr(ticks, "open_socket", lambda **kwargs: socket)
    sha = ticks._sha

    def changed(path: Path) -> str:
        if path.name == "ticks.py" and clock.now > 10:
            return "changed"
        return sha(path)

    monkeypatch.setattr(ticks, "_sha", changed)
    result = capture_ticks(tmp_path / "ticks", seconds=30)
    assert result["complete"] is False
    assert result["continuous_connection"] is False


def test_wrong_book_speed_stops_capture(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, clock: Clock) -> None:
    socket = Socket(clock)
    original = socket.recv

    def receive() -> str:
        message = json.loads(original())
        if message["channel"] == "subscriptionResponse" and message["data"]["subscription"]["type"] == "l2Book":
            message["data"]["subscription"]["fast"] = False
        return json.dumps(message)

    monkeypatch.setattr(socket, "recv", receive)
    monkeypatch.setattr(ticks, "open_socket", lambda **kwargs: socket)
    result = capture_ticks(tmp_path / "ticks", seconds=30)
    assert result["complete"] is False
    assert "fast mode" in str(result["reason"])
