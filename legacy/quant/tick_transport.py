"""Bound public WebSocket frames before allocating their payloads.

websocket-client 1.9.2 has no receive-size option. Its pinned private frame
buffer is the interception point before payload reads; upgrades must rerun the
fake-wire regressions. Fragmented messages are deliberately unsupported so
continuations cannot bypass the per-message cap through aggregation.
"""

from __future__ import annotations

import math
from collections.abc import Callable
from typing import cast

from websocket import ABNF, WebSocket
from websocket._abnf import frame_buffer

MAX_FRAME_BYTES = 1024 * 1024


class _BoundedFrames(frame_buffer):
    def recv_length(self) -> None:
        if self.header is not None and (not self.header[0] or self.header[4] == ABNF.OPCODE_CONT):
            raise ValueError("WebSocket fragmented frames are unsupported")
        super().recv_length()
        if self.length is not None and self.length > MAX_FRAME_BYTES:
            raise ValueError("WebSocket frame exceeds 1 MiB")


def open_socket(timeout: float) -> WebSocket:
    """Connect only to public mainnet, retaining certificate verification."""
    if type(timeout) not in (int, float) or not math.isfinite(timeout) or timeout <= 0:
        raise ValueError("WebSocket timeout must be finite and positive")
    connection = WebSocket()
    connection.frame_buffer = _BoundedFrames(cast(Callable[[int], bytes], connection._recv), False)
    ready = False
    try:
        cast(Callable[..., None], connection.connect)("wss://api.hyperliquid.xyz/ws", timeout=timeout, redirect_limit=0)
        ready = True
    finally:
        if not ready:
            cast(Callable[[], None], connection.shutdown)()
    return connection
