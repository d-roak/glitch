import os
import socket
import struct
from collections.abc import Iterator
from contextlib import contextmanager
from fcntl import LOCK_EX, LOCK_NB, flock
from pathlib import Path
from threading import Event

import pytest
from glitch.sandbox import (
    HOUR_MS,
    Bar,
    LookaheadViolation,
    ReplayConfig,
    SandboxCancelled,
    SandboxError,
    _decode,
    _listener_lease,
    _run,
    backtest,
)
from glitch.sandbox._protocol import read_frame

BARS: list[Bar] = [(i * HOUR_MS, "100", "101", "99", "100") for i in range(5)]
CONFIG: ReplayConfig = {
    "initial_cash": "100",
    "exposure": "0.25",
    "min_notional": "10",
    "size_decimals": 2,
    "fee_bps": "10",
    "slippage_bps": "0",
    "credit_funding": True,
}


def test_cancel_before_launch() -> None:
    cancelled = Event()
    cancelled.set()
    with pytest.raises(SandboxCancelled):
        backtest("raise AssertionError", BARS, [], None, cancel=cancelled, **CONFIG)


@pytest.mark.parametrize("output", [b"", b"S", b"S\x02", b"S\x00extra", b"E\xff"])
def test_signal_protocol_rejects_malformed_output(output: bytes) -> None:
    with pytest.raises(SandboxError, match="malformed"):
        _decode(output, 1)


def test_lookahead_violation_unwinds_through_contextmanager() -> None:
    @contextmanager
    def enclosing_trial() -> Iterator[None]:
        yield

    with pytest.raises(LookaheadViolation, match="bar 3 on replay of 6 bars"), enclosing_trial():
        raise LookaheadViolation(6, 3)


def test_missing_transport_fails_closed(tmp_path: Path) -> None:
    with pytest.raises(SandboxError, match="runner unavailable"):
        _run(
            "raise AssertionError",
            BARS,
            [],
            None,
            Event(),
            tmp_path / "missing" / "runner.sock",
            lock_path=tmp_path / "listener.lock",
        )


def test_listener_preserves_unexpected_file(tmp_path: Path) -> None:
    socket_path = tmp_path / "runner.sock"
    socket_path.write_text("existing listener")
    with pytest.raises(SandboxError, match="unexpected listener path"):
        _run("raise AssertionError", BARS, [], None, Event(), socket_path, lock_path=tmp_path / "listener.lock")
    assert socket_path.read_text() == "existing listener"


def test_listener_keeps_active_socket_and_reclaims_orphan(tmp_path: Path) -> None:
    socket_path = tmp_path / "runner.sock"
    lock_path = tmp_path / "listener.lock"
    with _listener_lease(socket_path, lock_path), socket.socket(socket.AF_UNIX) as active:
        active.bind(str(socket_path))
        active.listen()
        with pytest.raises(SandboxError, match="another evaluation owns the listener"):
            _run("raise AssertionError", BARS, [], None, Event(), socket_path, lock_path=lock_path)
        assert socket_path.is_socket()

    assert socket_path.is_socket()
    with _listener_lease(socket_path, lock_path), socket.socket(socket.AF_UNIX) as replacement:
        replacement.bind(str(socket_path))
        replacement.listen()


def test_shared_directory_lock_does_not_block_feeds(tmp_path: Path) -> None:
    shared = tmp_path / "shared"
    shared.mkdir()
    directory = os.open(shared, os.O_RDONLY | os.O_DIRECTORY)
    try:
        flock(directory, LOCK_EX | LOCK_NB)
        socket_path = shared / "runner.sock"
        with _listener_lease(socket_path, tmp_path / "feeds.lock"), socket.socket(socket.AF_UNIX) as listener:
            listener.bind(str(socket_path))
            listener.listen()
    finally:
        os.close(directory)


def test_frame_rejects_oversized_declaration_before_reading_body() -> None:
    client, server = socket.socketpair()
    with client, server:
        os.write(client.fileno(), struct.pack("!I", 1024))
        with pytest.raises(ValueError, match="exceeds its budget"):
            read_frame(server, 4, lambda: None)
