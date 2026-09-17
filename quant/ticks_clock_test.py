"""Issue 33 regressions; active capture source must stay unchanged until finalization."""

from __future__ import annotations

import json
import time
from pathlib import Path
from typing import cast

import pytest
import websocket

from quant import ticks
from quant.ticks import capture_ticks
from quant.ticks_test import Clock, Socket

EPOCH = 1_700_000_000


class JumpClock(Clock):
    def __init__(self, jump_seconds: float, jump_at: float = 10.0) -> None:
        self.now = 0.0
        self.jump_seconds = jump_seconds
        self.jump_at = jump_at
        self.offset = 0.0

    def advance(self, seconds: float) -> None:
        super().advance(seconds)
        if self.now >= self.jump_at:
            self.offset = self.jump_seconds

    def wall(self) -> float:
        return EPOCH + self.now + self.offset


class RecordingSocket(Socket):
    def __init__(self, clock: JumpClock, output: Path) -> None:
        super().__init__(clock)
        self.output = output
        self.progress: list[dict[str, object]] = []

    def recv(self) -> str:
        progress = self.output / "progress.json"
        if progress.exists():
            self.progress.append(cast(dict[str, object], json.loads(progress.read_bytes())))
        return super().recv()


def environment(
    monkeypatch: pytest.MonkeyPatch, output: Path, jump_seconds: float, *, jump_at: float = 10.0
) -> tuple[JumpClock, RecordingSocket]:
    clock = JumpClock(jump_seconds, jump_at)
    socket = RecordingSocket(clock, output)
    monkeypatch.setattr(time, "monotonic", lambda: clock.now)
    monkeypatch.setattr(time, "monotonic_ns", lambda: int(clock.now * 1e9))
    monkeypatch.setattr(time, "time", clock.wall)
    monkeypatch.setattr(time, "time_ns", lambda: int(clock.wall() * 1e9))
    monkeypatch.setattr(time, "sleep", clock.advance)
    monkeypatch.setattr(ticks, "open_socket", lambda **kwargs: socket)
    return clock, socket


def test_forward_wall_jump_stops_without_waiting_remaining_monotonic_duration(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    output = tmp_path / "capture"
    clock, socket = environment(monkeypatch, output, 120)
    capture_ticks(output, seconds=60)
    assert clock.now < 12, "Wall deadline passed at monotonic second 10; do not continue to monotonic second 60"
    assert socket.closed
    assert (output / "summary.json").is_file()


def test_forward_jump_during_subscription_pacing_stops_sending_subscriptions(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    output = tmp_path / "capture"
    clock, socket = environment(monkeypatch, output, 120, jump_at=1)
    capture_ticks(output, seconds=60)
    subscriptions = [item for item in socket.sent if item["method"] == "subscribe"]
    assert len(subscriptions) < 24, "Subscription pacing must honor the same wall deadline as the receive loop"
    assert clock.now < 2
    assert socket.closed


def test_forward_wall_jump_during_backoff_prevents_another_connection_attempt(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    output = tmp_path / "capture"
    clock, _ = environment(monkeypatch, output, 120)
    attempts = 0

    def disconnected(**kwargs: object) -> Socket:
        nonlocal attempts
        attempts += 1
        clock.advance(1)
        raise websocket.WebSocketConnectionClosedException()

    monkeypatch.setattr(ticks, "open_socket", disconnected)
    result = capture_ticks(output, seconds=60)
    assert attempts == 2, "The wall deadline expires in the second backoff; a third connection must not be opened"
    assert result["connection_attempts"] == attempts
    assert result["complete"] is False


def test_backward_wall_jump_still_stops_at_monotonic_deadline(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    output = tmp_path / "capture"
    clock, socket = environment(monkeypatch, output, -120)
    capture_ticks(output, seconds=60)
    assert 60 <= clock.now < 62, "A backwards wall correction must not extend the monotonic duration budget"
    assert socket.closed


@pytest.mark.parametrize("jump_seconds", [-120.0, 120.0])
def test_summary_and_final_progress_expose_signed_clock_divergence(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, jump_seconds: float
) -> None:
    output = tmp_path / "capture"
    clock, _ = environment(monkeypatch, output, jump_seconds)
    result = capture_ticks(output, seconds=60)
    assert result["wall_elapsed_seconds"] == pytest.approx(round(clock.now + jump_seconds, 3), abs=0.002)
    assert result["wall_minus_monotonic_seconds"] == pytest.approx(jump_seconds, abs=0.002)
    for name in ("summary.json", "progress.json"):
        saved = cast(dict[str, object], json.loads((output / name).read_bytes()))
        assert saved["wall_elapsed_seconds"] == result["wall_elapsed_seconds"]
        assert saved["wall_minus_monotonic_seconds"] == result["wall_minus_monotonic_seconds"]


@pytest.mark.parametrize("jump_seconds", [-15.0, 15.0])
def test_in_progress_snapshots_expose_divergence_before_capture_ends(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, jump_seconds: float
) -> None:
    output = tmp_path / "capture"
    _, socket = environment(monkeypatch, output, jump_seconds)
    capture_ticks(output, seconds=60)
    after_jump = [row for row in socket.progress if cast(float, row["elapsed_seconds"]) > 12]
    assert after_jump, "The fake stream must exercise progress writes after the clock jump"
    for row in after_jump:
        assert row["wall_minus_monotonic_seconds"] == pytest.approx(jump_seconds, abs=0.002)
        assert row["wall_elapsed_seconds"] == pytest.approx(
            cast(float, row["elapsed_seconds"]) + jump_seconds, abs=0.002
        )
