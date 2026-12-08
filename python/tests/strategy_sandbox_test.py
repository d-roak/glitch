import json
import os
import subprocess
from collections.abc import Iterator
from contextlib import contextmanager
from decimal import Decimal
from pathlib import Path
from threading import Event, Timer
from time import monotonic

import pytest
from glitch.sandbox import (
    HOUR_MS,
    MEMORY_BYTES,
    Bar,
    LookaheadViolation,
    ReplayConfig,
    SandboxCancelled,
    SandboxError,
    _decode,
    _run,
    _scope_environment,
    _scoped_command,
    backtest,
)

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


def strategy(body: str) -> str:
    return "from array import array\nclass Test:\n def signal(self, batch, params):\n  " + body.replace("\n", "\n  ")


@pytest.fixture(scope="module")
def bubblewrap() -> None:
    def unavailable(reason: str) -> None:
        if os.environ.get("GLITCH_REQUIRE_SANDBOX_TESTS") == "1":
            pytest.fail(reason)
        pytest.skip(reason)

    if not Path("/usr/bin/bwrap").is_file():
        unavailable("Bubblewrap is not installed")
    probe = subprocess.run(
        [
            "/usr/bin/bwrap",
            "--unshare-all",
            "--unshare-user",
            "--disable-userns",
            "--die-with-parent",
            "--clearenv",
            "--",
            "/no-such-executable",
        ],
        env={},
        capture_output=True,
        text=True,
        timeout=5,
        check=False,
    )
    if "No permissions to create new namespace" in probe.stderr or "Operation not permitted" in probe.stderr:
        unavailable("Host policy blocks Bubblewrap namespaces")
    assert "execvp /no-such-executable: No such file or directory" in probe.stderr
    scope = subprocess.run(
        _scoped_command(["/usr/bin/true"]),
        env=_scope_environment(),
        capture_output=True,
        text=True,
        timeout=5,
        check=False,
    )
    if scope.returncode != 0:
        unavailable(f"Cannot create a verified user memory scope: {scope.stderr.strip()}")


def test_cancel_before_launch() -> None:
    cancelled = Event()
    cancelled.set()
    with pytest.raises(SandboxCancelled):
        backtest("raise AssertionError", BARS, [], None, cancel=cancelled, **CONFIG)


@pytest.mark.parametrize("output", [b"", b"S", b"S\x02", b"S\x00extra", b"E\xff"])
def test_signal_protocol_rejects_malformed_output(output: bytes) -> None:
    with pytest.raises(SandboxError, match="malformed"):
        _decode(output, 1)


def test_native_replay(bubblewrap: None) -> None:
    source = strategy("return array('b', [1] * len(batch.candles))")
    result = json.loads(backtest(source, BARS, [], None, cancel=Event(), **CONFIG))
    assert result["live_eligible"] is False
    assert result["statistics"]["trades"] == 1
    assert [Decimal(pnl) for pnl in result["statistics"]["closed_pnl"]] == [Decimal("-0.048")]
    assert result["fills"][0]["time_ms"] == HOUR_MS
    assert Decimal(result["fills"][0]["fee"]) == Decimal("0.024")


def test_lookahead_and_funding_cutoff(bubblewrap: None) -> None:
    source = strategy("return array('b', [int(len(batch.candles) > 1)] * len(batch.candles))")
    with pytest.raises(LookaheadViolation, match="bar 0 on replay of 1 bars"):
        backtest(source, BARS, [], None, cancel=Event(), **CONFIG)

    source = strategy(
        "return array('b', [int(any(e.time_ms < c.end_ms for e in batch.funding)) for c in batch.candles])"
    )
    backtest(source, BARS, [(HOUR_MS, "0.01")], None, cancel=Event(), **CONFIG)
    source = strategy("return array('b', [int(bool(batch.funding))] * len(batch.candles))")
    with pytest.raises(LookaheadViolation):
        backtest(source, BARS, [(HOUR_MS, "0.01")], None, cancel=Event(), **CONFIG)


def test_host_boundary(bubblewrap: None, tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    canary = tmp_path / "host_canary"
    canary.write_text("test data")
    monkeypatch.setenv("GLITCH_SANDBOX_CANARY", "test data")
    with canary.open() as inherited:
        inherited_fd = inherited.fileno()
        source = strategy(
            "import errno, os, socket\n"
            "assert not os.environ\n"
            "assert os.uname().nodename == 'glitch-strategy'\n"
            "assert not os.path.exists(params[0])\n"
            "assert not any(os.path.exists(p) for p in ('/proc', '/home', '/etc', '/root'))\n"
            "try:\n os.fstat(params[1])\nexcept OSError as error:\n assert error.errno == errno.EBADF\n"
            "else:\n raise AssertionError('inherited host descriptor')\n"
            "try:\n socket.socket()\nexcept PermissionError:\n pass\n"
            "else:\n raise AssertionError('network socket available')\n"
            "with open('/tmp/test', 'w') as stream:\n stream.write('ok')\n"
            "try:\n open('/app/worker.py', 'wb')\nexcept OSError as error:\n assert error.errno == errno.EROFS\n"
            "else:\n raise AssertionError('writable runtime')\n"
            "return array('b', [0] * len(batch.candles))"
        )

        os.set_inheritable(inherited_fd, True)
        assert _run(source, BARS, [], [str(canary), inherited_fd], Event(), monotonic() + 5) == [0] * len(BARS)


def test_process_and_memory_limits(bubblewrap: None) -> None:
    source = strategy(
        "import os\n"
        "for _ in range(8):\n"
        " try:\n  pid = os.fork()\n"
        " except PermissionError:\n  continue\n"
        " if pid == 0:\n  os._exit(0)\n"
        " os.waitpid(pid, 0)\n raise AssertionError('process creation succeeded')\n"
        "return array('b', [0] * len(batch.candles))"
    )
    assert _run(source, BARS, [], None, Event(), monotonic() + 5) == [0] * len(BARS)
    source = strategy(
        "import errno\n"
        "try:\n bytearray(256 * 1024 * 1024)\n"
        "except MemoryError:\n pass\n"
        "else:\n raise AssertionError('allocation exceeded address-space ceiling')\n"
        "try:\n open('/tmp/size', 'wb').write(b'x' * (2 * 1024 * 1024))\n"
        "except OSError as error:\n assert error.errno == errno.EFBIG\n"
        "else:\n raise AssertionError('write exceeded file-size ceiling')\n"
        "return array('b', [0] * len(batch.candles))"
    )
    assert _run(source, BARS, [], None, Event(), monotonic() + 5) == [0] * len(BARS)


@pytest.mark.parametrize(
    ("body", "error"),
    [
        ("while True: pass", "failed before returning"),
        ("return array('b', [2] * len(batch.candles))", "malformed"),
        ("return [0] * len(batch.candles)", "failed before returning"),
        ("return array('b', [0] * (len(batch.candles) + 1))", "output budget"),
    ],
)
def test_rejects_unusable_strategy(bubblewrap: None, body: str, error: str) -> None:
    with pytest.raises(SandboxError, match=error):
        _run(strategy(body), BARS, [], None, Event(), monotonic() + 8)


@pytest.mark.parametrize(
    ("name", "arguments"),
    [
        ("shmget", "0, 0, 0"),
        ("msgget", "0x715ba, 0"),
        ("semget", "0, -1, 0"),
        ("mq_open", "b'/invalid/name', 0"),
        ("memfd_create", "b'probe', -1"),
    ],
)
def test_ipc_allocators_are_denied(bubblewrap: None, name: str, arguments: str) -> None:
    source = strategy(
        "import ctypes, errno\n"
        "libc = ctypes.CDLL('/lib/x86_64-linux-gnu/libc.so.6', use_errno=True)\n"
        f"assert libc.{name}({arguments}) == -1\n"
        "assert ctypes.get_errno() == errno.EPERM\n"
        "return array('b', [0] * len(batch.candles))"
    )
    assert _run(source, BARS, [], None, Event(), monotonic() + 5) == [0] * len(BARS)


def test_memory_scope_enforces_kernel_limit(bubblewrap: None) -> None:
    # Trusted test program, with no worker RLIMIT_AS, exercises the cgroup itself.
    command = _scoped_command(
        ["/usr/bin/python3.12", "-I", "-S", "-c", f"bytearray({MEMORY_BYTES + 16 * 1024 * 1024})"]
    )
    result = subprocess.run(
        command,
        env=_scope_environment(),
        capture_output=True,
        timeout=8,
        check=False,
    )
    assert result.returncode == -9, result.stderr.decode()


@pytest.mark.parametrize(
    ("expected", "actual"),
    [
        (f"--property=MemoryMax={MEMORY_BYTES}", f"--property=MemoryMax={MEMORY_BYTES - 4096}"),
        ("--property=MemorySwapMax=0", "--property=MemorySwapMax=4096"),
    ],
)
def test_memory_scope_refuses_unverified_limits(
    bubblewrap: None,
    tmp_path: Path,
    expected: str,
    actual: str,
) -> None:
    marker = tmp_path / "launched"
    command = _scoped_command(["/usr/bin/touch", str(marker)])
    # Change the limit applied by systemd while keeping the trusted check intact.
    command[command.index(expected)] = actual
    result = subprocess.run(
        command,
        env=_scope_environment(),
        capture_output=True,
        timeout=5,
        check=False,
    )
    assert b"Sandbox memory scope could not be verified" in result.stderr
    assert result.returncode != 0
    assert not marker.exists()


def test_lookahead_violation_unwinds_through_contextmanager() -> None:
    @contextmanager
    def enclosing_trial() -> Iterator[None]:
        yield

    with pytest.raises(LookaheadViolation, match="bar 3 on replay of 6 bars"), enclosing_trial():
        raise LookaheadViolation(6, 3)


def test_wall_timeout_and_cancellation(bubblewrap: None) -> None:
    source = strategy("import time\ntime.sleep(30)")
    with pytest.raises(SandboxError, match="wall-clock"):
        _run(source, BARS, [], None, Event(), monotonic() + 0.3)
    cancel = Event()
    timer = Timer(0.3, cancel.set)
    timer.start()
    try:
        with pytest.raises(SandboxCancelled):
            _run(source, BARS, [], None, cancel, monotonic() + 5)
    finally:
        timer.cancel()
        timer.join()
