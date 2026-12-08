"""Run dashboard strategies in disposable Linux sandboxes before native paper replay."""

from __future__ import annotations

import json
import os
import selectors
import signal
import subprocess
from dataclasses import dataclass
from pathlib import Path
from threading import Event
from time import monotonic
from typing import TypedDict, Unpack
from uuid import uuid4

from glitch.engine import replay_hourly

HOUR_MS = 3_600_000
MAX_BARS = 10_000
MAX_INPUT = 4 * 1024 * 1024
WALL_SECONDS = 12.0
# The scope is a teardown backstop if the supervisor cannot enforce the wall budget.
SCOPE_SECONDS = 15
MEMORY_BYTES = 128 * 1024 * 1024

type Bar = tuple[int, str, str, str, str]
type Funding = tuple[int, str]
type Json = None | bool | int | float | str | list[Json] | dict[str, Json]


class SandboxError(RuntimeError):
    """The strategy did not produce an accepted result."""


class SandboxCancelled(SandboxError):
    """The operator cancelled the run."""


@dataclass
class LookaheadViolation(SandboxError):
    prefix_bars: int
    mismatch_bar: int

    def __str__(self) -> str:
        return f"Lookahead check failed at bar {self.mismatch_bar} on replay of {self.prefix_bars} bars"


class ReplayConfig(TypedDict):
    initial_cash: str
    exposure: str
    min_notional: str
    size_decimals: int
    fee_bps: str
    slippage_bps: str
    credit_funding: bool


def _command() -> list[str]:
    # First supported runtime: Ubuntu 24.04 amd64 system packages.
    stdlib = Path("/usr/lib/python3.12")
    if any((stdlib / name).exists() or (stdlib / name).is_symlink() for name in ("site-packages", "dist-packages")):
        raise SandboxError("Sandbox standard library contains third-party packages")
    package = Path(__file__).resolve().parent.parent
    mounts = [
        ("/usr/bin/python3.12", "/usr/bin/python3.12"),
        (str(stdlib), str(stdlib)),
        ("/lib64/ld-linux-x86-64.so.2", "/lib64/ld-linux-x86-64.so.2"),
        (str(package / "sandbox" / "_worker.py"), "/app/worker.py"),
        (str(package / "techniques" / "_inputs.py"), "/app/glitch/techniques/_inputs.py"),
    ]
    for name in ("libc.so.6", "libm.so.6", "libz.so.1", "libexpat.so.1", "libffi.so.8", "libseccomp.so.2"):
        path = f"/lib/x86_64-linux-gnu/{name}"
        mounts.append((path, path))
    command = [
        "/usr/bin/bwrap",
        "--unshare-all",
        "--unshare-user",
        "--disable-userns",
        "--die-with-parent",
        "--clearenv",
        "--hostname",
        "glitch-strategy",
        "--cap-drop",
        "ALL",
    ]
    for source, target in mounts:
        command.extend(("--ro-bind", source, target))
    command.extend(
        (
            "--size",
            "8388608",
            "--tmpfs",
            "/tmp",
            "--remount-ro",
            "/",
            "--chdir",
            "/tmp",
            "--",
            "/usr/bin/python3.12",
            "-I",
            "-S",
            "-B",
            "/app/worker.py",
        )
    )
    return command


def _scoped_command(command: list[str]) -> list[str]:
    scope = f"glitch-strategy-{uuid4().hex}.scope"
    memory = str(MEMORY_BYTES)
    return [
        "/usr/bin/systemd-run",
        "--user",
        "--scope",
        "--quiet",
        "--collect",
        f"--unit={scope}",
        f"--property=MemoryMax={memory}",
        "--property=MemorySwapMax=0",
        f"--property=RuntimeMaxSec={SCOPE_SECONDS}s",
        "--property=TimeoutStopSec=1s",
        "--",
        "/usr/bin/python3.12",
        "-I",
        "-S",
        "-B",
        str(Path(__file__).resolve().with_name("_scope.py")),
        scope,
        memory,
        *command,
    ]


def _scope_environment() -> dict[str, str]:
    return {"XDG_RUNTIME_DIR": f"/run/user/{os.getuid()}"}


def _check_deadline(cancel: Event, deadline: float) -> None:
    if cancel.is_set():
        raise SandboxCancelled("Strategy run cancelled")
    if monotonic() >= deadline:
        raise SandboxError("Strategy exceeded its wall-clock budget")


def _exchange(process: subprocess.Popen[bytes], payload: bytes, expected: int, cancel: Event, deadline: float) -> bytes:
    assert process.stdin is not None and process.stdout is not None
    stdin, stdout = process.stdin, process.stdout
    pending = memoryview(payload)
    output = bytearray()
    with selectors.DefaultSelector() as selector:
        for pipe, event in ((stdin, selectors.EVENT_WRITE), (stdout, selectors.EVENT_READ)):
            os.set_blocking(pipe.fileno(), False)
            selector.register(pipe, event)
        while selector.get_map() or process.poll() is None:
            _check_deadline(cancel, deadline)
            for key, _ in selector.select(0.05):
                if key.fileobj is stdin:
                    try:
                        pending = pending[os.write(key.fd, pending[:65536]) :]
                    except BrokenPipeError:
                        pending = pending[:0]
                    if not pending:
                        selector.unregister(stdin)
                        stdin.close()
                else:
                    chunk = os.read(key.fd, expected + 1 - len(output))
                    if not chunk:
                        selector.unregister(stdout)
                    output.extend(chunk)
                    if len(output) > expected:
                        raise SandboxError("Strategy exceeded its output budget")
    return bytes(output)


def _decode(output: bytes, count: int) -> list[int]:
    if len(output) != count + 1 or output[:1] != b"S" or any(value not in (0, 1, 255) for value in output[1:]):
        raise SandboxError("Strategy returned malformed signals")
    return [-1 if value == 255 else value for value in output[1:]]


def _run(
    source: str, bars: list[Bar], funding: list[Funding], params: Json, cancel: Event, deadline: float
) -> list[int]:
    _check_deadline(cancel, deadline)
    try:
        payload = json.dumps([source, bars, funding, params], allow_nan=False).encode("ascii")
    except (ValueError, TypeError, RecursionError) as error:
        raise SandboxError("Strategy input must be JSON serializable") from error
    if len(payload) > MAX_INPUT:
        raise SandboxError("Strategy exceeded its input budget")
    try:
        process = subprocess.Popen(
            _scoped_command(_command()),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            env=_scope_environment(),
            close_fds=True,
            start_new_session=True,
        )
    except OSError as error:
        raise SandboxError("Could not start the strategy sandbox") from error
    with process:
        try:
            output = _exchange(process, payload, len(bars) + 1, cancel, deadline)
        finally:
            if process.returncode is None:
                # Bubblewrap's PID namespace and parent-death handling also tear down its child.
                try:
                    os.killpg(process.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
    _check_deadline(cancel, deadline)
    if process.returncode:
        raise SandboxError("Sandbox or memory scope setup failed, or the strategy failed before returning signals")
    return _decode(output, len(bars))


def backtest(
    source: str,
    bars: list[Bar],
    funding: list[Funding],
    params: Json,
    *,
    cancel: Event,
    **config: Unpack[ReplayConfig],
) -> str:
    """Replay trusted feed rows using sandboxed signals and native accounting.

    A prefix mismatch fails the trial. A clean sample is not a proof of causality.
    """
    if not 2 <= len(bars) <= MAX_BARS or len(funding) > MAX_BARS or len(source) > 65536:
        raise SandboxError("Strategy input falls outside the supported size limits")
    deadline = monotonic() + WALL_SECONDS
    signals = _run(source, bars, funding, params, cancel, deadline)
    count = len(bars)
    for prefix in sorted({max(1, count // 4), count // 2, count * 3 // 4, count - 1}):
        end = bars[prefix - 1][0] + HOUR_MS
        truncated = _run(source, bars[:prefix], [row for row in funding if row[0] < end], params, cancel, deadline)
        for index, (actual, expected) in enumerate(zip(truncated, signals[:prefix], strict=True)):
            if actual != expected:
                raise LookaheadViolation(prefix, index)
    _check_deadline(cancel, deadline)
    return replay_hourly(bars, funding, signals, statistics=True, **config)
