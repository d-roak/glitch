"""Verify the worker filesystem policy and the unavailable-Landlock path."""

import ctypes
import errno
import json
import os
import subprocess
import sys
from pathlib import Path

probe = Path("/landlock-probe")
sentinel = probe / "sentinel"
sentinel.write_text("test-only input")
assert os.access(probe, os.W_OK)
source = """
from array import array
import errno

class Strategy:
    def signal(self, batch, params):
        for action in (lambda: open("/landlock-probe/sentinel"), lambda: open("/landlock-probe/marker", "x")):
            try:
                action()
            except OSError as error:
                assert error.errno == errno.EACCES
            else:
                raise AssertionError("Landlock allowed access outside the runtime")
        return array("b", [0])
"""
payload = [source, [[0, "100", "100", "100", "100"]], [], None]
command = [sys.executable, "-I", "-S", "-B", "/app/worker.py"]
worker = subprocess.run(command, input=json.dumps(payload).encode(), capture_output=True, env={}, timeout=5, check=True)
assert worker.stdout == b"S\x00"
assert list(probe.iterdir()) == [sentinel]

# Simulate a host policy that denies Landlock. This filter is inherited only
# by the second probe, in this disposable test container.
seccomp = ctypes.CDLL("libseccomp.so.2")
seccomp.seccomp_init.argtypes = [ctypes.c_uint32]
seccomp.seccomp_init.restype = ctypes.c_void_p
seccomp.seccomp_rule_add.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_int, ctypes.c_uint]
seccomp.seccomp_syscall_resolve_name.argtypes = [ctypes.c_char_p]
seccomp.seccomp_syscall_resolve_name.restype = ctypes.c_int
seccomp.seccomp_load.argtypes = [ctypes.c_void_p]
seccomp.seccomp_release.argtypes = [ctypes.c_void_p]
context = seccomp.seccomp_init(0x7FFF0000)  # SCMP_ACT_ALLOW
assert context
try:
    create = seccomp.seccomp_syscall_resolve_name(b"landlock_create_ruleset")
    assert create >= 0
    assert seccomp.seccomp_rule_add(context, 0x00050000 | errno.ENOSYS, create, 0) == 0  # SCMP_ACT_ERRNO
    assert seccomp.seccomp_load(context) == 0
finally:
    seccomp.seccomp_release(context)
worker = subprocess.run(
    command, input=json.dumps(payload).encode(), capture_output=True, env={}, timeout=5, check=False
)
assert worker.returncode != 0 and not worker.stdout
assert b"Strategy worker requires Landlock ABI 3 or later" in worker.stderr, worker.stderr
