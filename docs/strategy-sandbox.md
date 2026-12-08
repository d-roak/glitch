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
A seccomp filter denies sockets and process or thread creation before
source execution. A bounded stdout protocol rejects extra output. The
runner discards worker stderr.

There are hard limits of 2 CPU seconds, 128 MiB of address space, one user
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
before accounting. This sampled check can also reject nondeterministic
strategies, and agreement provides evidence only for the tested cuts.
Native paper replay calculates fills and statistics outside the sandbox
and returns `live_eligible: false`.

## Service configuration

Install distribution packages `bubblewrap`, `python3.12`, and
`libseccomp2` and their dependencies on Ubuntu 24.04 amd64. Use the
unprivileged Bubblewrap executable and a dedicated unprivileged service
account. Verify the root-owned runtime files are visible to the unit and
keep the system stdlib free of site or dist packages.

Keep `NoNewPrivileges=yes` with unprivileged Bubblewrap. The service's
`RestrictNamespaces=`, seccomp `SystemCallFilter=`, and host LSM profile
must permit Bubblewrap to create the requested user, mount, PID, network,
IPC, UTS, and supported cgroup namespaces and perform its mount setup.
Ubuntu's AppArmor policy must allow user namespace creation by the
Bubblewrap executable. The worker installs an additional seccomp filter,
so the unit must allow filter installation. Keep `KillMode=control-group`
for teardown on service stop. If the deployed policy denies any required
operation, leave the runner unavailable until its exact service profile
can pass the isolation tests. No fallback is provided.

Run `uv run pytest python/tests/strategy_sandbox_test.py` on a host with
the runtime installed and namespace creation enabled. Inspect skips as
well as failures before enabling the runner. Run the same tests under the
intended service hardening to verify installation-specific policies.

The feeds HTTP routes, job worker and trial journal need to call this
boundary and persist outcomes. This module does not expose a server or
take ownership of trial persistence.
