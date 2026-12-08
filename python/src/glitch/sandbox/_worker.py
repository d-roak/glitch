"""Trusted sandbox entry point. Never run this script directly on the host."""

from __future__ import annotations

import ctypes
import errno
import fcntl
import json
import os
import resource
import sys
from array import array
from dataclasses import dataclass
from decimal import Decimal
from types import ModuleType


@dataclass(frozen=True, slots=True)
class Candle:
    start_ms: int
    end_ms: int
    open: Decimal
    high: Decimal
    low: Decimal
    close: Decimal


@dataclass(frozen=True, slots=True)
class Funding:
    time_ms: int
    rate: Decimal


class _ArgCompare(ctypes.Structure):
    _fields_ = [
        ("arg", ctypes.c_uint),
        ("op", ctypes.c_uint),
        ("datum_a", ctypes.c_uint64),
        ("datum_b", ctypes.c_uint64),
    ]


class _PathBeneath(ctypes.Structure):
    _pack_ = 1  # Linux UAPI struct landlock_path_beneath_attr is packed.
    _fields_ = [("allowed_access", ctypes.c_uint64), ("parent_fd", ctypes.c_int32)]


def _restrict_writes(seccomp: ctypes.CDLL) -> None:
    libc = ctypes.CDLL(None, use_errno=True)
    libc.syscall.restype = ctypes.c_long

    def syscall(name: bytes) -> int:
        number = int(seccomp.seccomp_syscall_resolve_name(name))
        if number < 0:
            raise RuntimeError(f"Could not resolve {name.decode()}")
        return number

    create = syscall(b"landlock_create_ruleset")
    add_rule = syscall(b"landlock_add_rule")
    restrict_self = syscall(b"landlock_restrict_self")
    if libc.syscall(create, None, 0, 1) < 3:  # LANDLOCK_CREATE_RULESET_VERSION
        raise RuntimeError("Strategy worker requires Landlock ABI 3 or later")

    # Handle all ABI 3 filesystem changes. Leave execute/read policy to the
    # container and seccomp. Permit ordinary files and directories in scratch.
    write_file = 1 << 1
    remove_dir, remove_file, make_dir, make_reg = 1 << 4, 1 << 5, 1 << 7, 1 << 8
    refer, truncate = 1 << 13, 1 << 14
    scratch_access = write_file | remove_dir | remove_file | make_dir | make_reg | refer | truncate
    handled = ctypes.c_uint64(write_file | (((1 << 15) - 1) & ~((1 << 4) - 1)))
    ruleset = libc.syscall(create, ctypes.byref(handled), ctypes.sizeof(handled), 0)
    if ruleset < 0:
        raise OSError(ctypes.get_errno(), "Could not create the strategy write ruleset")
    try:
        scratch = os.open("/tmp", os.O_PATH | os.O_DIRECTORY | os.O_NOFOLLOW)
        try:
            rule = _PathBeneath(scratch_access, scratch)
            if libc.syscall(add_rule, ruleset, 1, ctypes.byref(rule), 0) != 0:  # LANDLOCK_RULE_PATH_BENEATH
                raise OSError(ctypes.get_errno(), "Could not authorize strategy scratch")
        finally:
            os.close(scratch)
        if libc.syscall(restrict_self, ruleset, 0) != 0:
            raise OSError(ctypes.get_errno(), "Could not enforce the strategy write ruleset")
    finally:
        os.close(ruleset)


def _restrict() -> None:
    for kind, limit in (
        (resource.RLIMIT_CPU, 2),
        (resource.RLIMIT_AS, 128 * 1024 * 1024),
        (resource.RLIMIT_NPROC, 1),
        (resource.RLIMIT_FSIZE, 1024 * 1024),
        (resource.RLIMIT_CORE, 0),
        (resource.RLIMIT_NOFILE, 64),
    ):
        resource.setrlimit(kind, (limit, limit))

    seccomp = ctypes.CDLL("libseccomp.so.2")
    seccomp.seccomp_init.argtypes = [ctypes.c_uint32]
    seccomp.seccomp_init.restype = ctypes.c_void_p
    seccomp.seccomp_rule_add.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_int, ctypes.c_uint]
    seccomp.seccomp_rule_add_array.argtypes = [
        ctypes.c_void_p,
        ctypes.c_uint32,
        ctypes.c_int,
        ctypes.c_uint,
        ctypes.POINTER(_ArgCompare),
    ]
    seccomp.seccomp_rule_add_array.restype = ctypes.c_int
    seccomp.seccomp_syscall_resolve_name.argtypes = [ctypes.c_char_p]
    seccomp.seccomp_syscall_resolve_name.restype = ctypes.c_int
    _restrict_writes(seccomp)
    seccomp.seccomp_load.argtypes = [ctypes.c_void_p]
    seccomp.seccomp_release.argtypes = [ctypes.c_void_p]
    seccomp.seccomp_release.restype = None
    context = seccomp.seccomp_init(0x00050000 | errno.EPERM)  # SCMP_ACT_ERRNO
    if not context:
        raise RuntimeError("Could not initialize sandbox syscall filter")
    try:
        allow = 0x7FFF0000  # SCMP_ACT_ALLOW
        # CPython, read-only module imports, and ordinary files on private tmpfs.
        # IPC objects, executable launches, process creation and sockets are denied.
        for name in b"""
            read write readv writev close lseek pread64 pwrite64
            fstat newfstatat statx stat lstat getdents64 openat access faccessat faccessat2
            readlink readlinkat getcwd chdir fchdir
            mkdir mkdirat unlink unlinkat rmdir rename renameat renameat2
            truncate ftruncate fsync fdatasync umask dup dup2 dup3
            mmap munmap mprotect mremap madvise brk
            clock_gettime clock_getres clock_nanosleep nanosleep gettimeofday
            futex rt_sigaction rt_sigprocmask rt_sigreturn sigaltstack restart_syscall
            getrandom getpid gettid getppid getuid geteuid getgid getegid uname
            exit exit_group
        """.split():
            number = int(seccomp.seccomp_syscall_resolve_name(name))
            if number < 0 or seccomp.seccomp_rule_add(context, allow, number, 0):
                raise RuntimeError("Could not configure sandbox syscall filter")
        # Descriptor queries are enough for the worker. Mutating commands can
        # register async signals for the parent via the shared pipe.
        number = seccomp.seccomp_syscall_resolve_name(b"fcntl")
        if number < 0:
            raise RuntimeError("Could not resolve fcntl for the sandbox syscall filter")
        for command in (fcntl.F_GETFD, fcntl.F_GETFL):
            condition = _ArgCompare(1, 4, command, 0)  # SCMP_CMP_EQ
            if seccomp.seccomp_rule_add_array(context, allow, number, 1, ctypes.byref(condition)):
                raise RuntimeError("Could not configure sandbox fcntl restrictions")
        if seccomp.seccomp_load(context):
            raise RuntimeError("Could not load sandbox syscall filter")
    finally:
        seccomp.seccomp_release(context)


def _main() -> None:
    _restrict()
    # CPython may initialize LC_CTYPE even with an empty inherited environment.
    os.environ.clear()
    sys.path.insert(0, "/app")
    from glitch.techniques._inputs import Batch

    source, bars, funding, params = json.load(sys.stdin)
    candles = tuple(
        Candle(start, start + 3_600_000, Decimal(open_), Decimal(high), Decimal(low), Decimal(close))
        for start, open_, high, low, close in bars
    )
    events = tuple(Funding(time_ms, Decimal(rate)) for time_ms, rate in funding)
    module = ModuleType("authored_strategy")
    sys.modules[module.__name__] = module
    exec(compile(source, "<strategy>", "exec"), module.__dict__)
    classes = {
        value
        for value in module.__dict__.values()
        if isinstance(value, type) and value.__module__ == module.__name__ and callable(getattr(value, "signal", None))
    }
    if len(classes) != 1:
        raise ValueError("Define exactly one class with a signal method")
    strategy = classes.pop()()
    result = strategy.signal(Batch(candles, events), params)
    if type(result) is not array or result.typecode != "b":
        raise ValueError("Strategy must return array('b')")
    sys.stdout.buffer.write(b"S" + result.tobytes())


if __name__ == "__main__":
    if __file__ != "/app/worker.py" or not sys.flags.isolated or not sys.flags.no_site:
        raise SystemExit("The strategy worker must be launched by the sandbox runner")
    _main()
