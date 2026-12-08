# Dashboard strategy sandbox

`glitch.sandbox.backtest` is the hourly paper runner for dashboard-authored
Python. It takes source, trusted feed rows in `glitch.engine.replay_hourly`
format, JSON params, a cancellation event, and explicit replay assumptions.
The strategy defines one locally declared class with a no-argument
constructor and a `signal(batch, params)` method. Return one signed
`array('b')` value per candle using `-1`, `0`, or `1`. Candle prices and
funding rates are `Decimal` values.

Each signal evaluation starts a fresh Bubblewrap sandbox, transfers data
over stdin, and returns a length-checked binary signal vector over stdout.
The worker uses an isolated Ubuntu 24.04 amd64 system CPython 3.12 with
read-only runtime mounts and just the Glitch worker and technique input
types. It has a read-only root, an 8 MiB private `/tmp`, an empty
environment, and private namespaces. It receives no home, procfs,
credential files, native Glitch bindings, or host application directories.
The private UTS namespace uses the hostname `glitch-strategy`. A
default-deny seccomp filter allows only the calls needed for ordinary
Python computation and private file I/O. It denies sockets, subprocesses,
System V IPC, POSIX message queues, and `memfd_create` before source execution. A bounded stdout protocol rejects extra output. The
runner discards worker stderr.

Each worker evaluation runs in its own systemd user scope with
`MemoryMax=128M` and `MemorySwapMax=0`. Before launching Bubblewrap, the
trusted launcher checks that its unique scope is active and both cgroup v2
limits are present with the requested values. The cgroup covers all
sandbox processes and charged kernel memory. A scope runtime limit and
short stop grace period also bound cleanup if the supervisor exits.

There are hard limits of 2 CPU seconds, 128 MiB of virtual address space, one user
process, 1 MiB per file, 64 descriptors, and no core dumps. The input
envelope is capped at 4 MiB, with up to 10,000 hourly candles and 65,536
source characters. The 12-second wall budget covers the full set of signal
evaluations. Cancellation during a signal evaluation kills the process
group. Bubblewrap's PID namespace and parent-death handling tear down the
sandbox when the launcher dies. Missing or misconfigured runtime components
cause the trial to fail.

The runner reruns source on prefixes at roughly 25%, 50%, 75% and one
bar before the end, deduplicating short histories. Each prefix excludes
funding from its next open onward. It reports the first mismatching
zero-based bar and prefix length as a `LookaheadViolation` and aborts
before accounting. Nondeterministic strategies can fail this
check, and a strategy can behave differently at the sampled sizes.
Display agreement as “no mismatch at sampled cutoffs.”
Native paper replay calculates fills and statistics outside the sandbox
and returns `live_eligible: false`.

## Service configuration

Install distribution packages `bubblewrap`, `python3.12`, and
`libseccomp2` and their dependencies on Ubuntu 24.04 amd64. Use the
unprivileged Bubblewrap executable and a dedicated unprivileged service
account. Verify the root-owned runtime files are visible to the unit and
keep the system stdlib free of site or dist packages.

The supervisor needs access to its systemd user manager at
`/run/user/<uid>` to start transient scopes, a unified cgroup v2 hierarchy
with the memory controller enabled for that manager, and a readable
`/sys/fs/cgroup` view of those scopes. Run under the same dedicated user
as the manager. A missing manager, controller, swap limit, or mounted
control file makes the runner unavailable. Keep `NoNewPrivileges=yes`
with unprivileged Bubblewrap. The service's
`RestrictNamespaces=`, seccomp `SystemCallFilter=`, and host LSM profile
must permit Bubblewrap to create the requested user, mount, PID, network,
IPC, UTS, and supported cgroup namespaces and perform its mount setup.
Ubuntu's AppArmor policy must allow user namespace creation by the
Bubblewrap executable. The worker installs an additional seccomp filter,
so the unit must allow filter installation. Keep `KillMode=control-group` for the
supervisor unit. Bubblewrap's parent-death handling and each transient
scope's runtime limit govern teardown of the separately scoped workers. If the deployed policy denies any required
operation, leave the runner unavailable until its exact service profile
can pass the isolation tests. No fallback is provided.

Run `GLITCH_REQUIRE_SANDBOX_TESTS=1 uv run pytest python/tests/strategy_sandbox_test.py`
on a host with Bubblewrap, user namespaces, and the cgroup prerequisites.
The flag makes missing prerequisites fail the live test suite. Run it
under the intended service hardening before enabling the runner.

The feeds HTTP routes, job worker and trial journal need to call this
boundary, limit concurrent trials, and persist outcomes. This module does not expose a server or
take ownership of trial persistence.
