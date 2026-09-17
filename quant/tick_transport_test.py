from __future__ import annotations

import struct
from collections.abc import Callable
from typing import cast

import pytest
from websocket import ABNF, WebSocket

from quant.tick_transport import open_socket


def receive_frame(connection: WebSocket) -> ABNF:
    return cast(Callable[[], ABNF], connection.recv_frame)()


def wire_socket(monkeypatch: pytest.MonkeyPatch, wire: bytes) -> tuple[WebSocket, list[int]]:
    remaining = bytearray(wire)
    reads: list[int] = []

    def receive(connection: WebSocket, size: int) -> bytes:
        reads.append(size)
        if not remaining:
            raise AssertionError("unexpected payload read")
        data = bytes(remaining[:size])
        del remaining[:size]
        return data

    def connect(connection: WebSocket, url: str, **options: object) -> None:
        assert url == "wss://api.hyperliquid.xyz/ws"
        assert options["timeout"] == 2.0

    monkeypatch.setattr(WebSocket, "_recv", receive)
    monkeypatch.setattr(WebSocket, "connect", connect)
    return open_socket(2.0), reads


@pytest.mark.parametrize("length", [1024 * 1024 + 1, 2**63, 2**64 - 1])
def test_rejects_oversized_64_bit_frame_before_payload_read(monkeypatch: pytest.MonkeyPatch, length: int) -> None:
    connection, reads = wire_socket(monkeypatch, b"\x81\x7f" + struct.pack("!Q", length))
    with pytest.raises(ValueError, match="1 MiB"):
        receive_frame(connection)
    assert reads == [2, 8]


@pytest.mark.parametrize("first_byte", [0x01, 0x02, 0x00, 0x80, 0x09])
def test_rejects_fragments_before_payload_read(monkeypatch: pytest.MonkeyPatch, first_byte: int) -> None:
    connection, reads = wire_socket(monkeypatch, bytes([first_byte, 3]))
    with pytest.raises(ValueError, match="fragment"):
        receive_frame(connection)
    assert reads == [2]


def test_accepts_text_and_control_ping(monkeypatch: pytest.MonkeyPatch) -> None:
    connection, _ = wire_socket(monkeypatch, b"\x81\x02{}\x89\x02hi")
    text = receive_frame(connection)
    ping = receive_frame(connection)
    assert (text.opcode, text.data, ping.opcode, ping.data) == (ABNF.OPCODE_TEXT, b"{}", ABNF.OPCODE_PING, b"hi")


def test_accepts_exact_frame_limit(monkeypatch: pytest.MonkeyPatch) -> None:
    payload = b"x" * (1024 * 1024)
    connection, _ = wire_socket(monkeypatch, b"\x81\x7f" + struct.pack("!Q", len(payload)) + payload)
    assert receive_frame(connection).data == payload


@pytest.mark.parametrize("timeout", [0.0, -1.0, float("nan"), float("inf"), True])
def test_rejects_invalid_timeout_before_connect(monkeypatch: pytest.MonkeyPatch, timeout: float) -> None:
    def unexpected_connect(*args: object, **kwargs: object) -> None:
        raise AssertionError("invalid timeout must not connect")

    monkeypatch.setattr(WebSocket, "connect", unexpected_connect)
    with pytest.raises(ValueError, match="timeout"):
        open_socket(timeout)


def test_failed_handshake_releases_socket(monkeypatch: pytest.MonkeyPatch) -> None:
    closed: list[bool] = []

    def connect(connection: WebSocket, url: str, **options: object) -> None:
        raise OSError("handshake failed")

    def shutdown(connection: WebSocket) -> None:
        closed.append(True)

    monkeypatch.setattr(WebSocket, "connect", connect)
    monkeypatch.setattr(WebSocket, "shutdown", shutdown)
    with pytest.raises(OSError, match="handshake failed"):
        open_socket(2.0)
    assert closed == [True]


def test_connection_preserves_tls_defaults_and_disallows_redirects(monkeypatch: pytest.MonkeyPatch) -> None:
    def connect(connection: WebSocket, url: str, **options: object) -> None:
        assert connection.sock_opt.sslopt == {}
        assert options == {"timeout": 1.0, "redirect_limit": 0}

    monkeypatch.setattr(WebSocket, "connect", connect)
    open_socket(1.0)
