# Dashboard strategy sandbox

The [feeds Compose deployment](container-deploy.md) leaves strategy execution
disabled pending a separate container runner. The Bubblewrap instructions below
describe the legacy host runner.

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
sandbox processes and charged kernel memory. A 15-second scope runtime backstop and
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

## Install the feeds supervisor

Build the locked workspace's Python wheel as part of the same release as
`glitch-feeds`. The usual Rust binaries and web bundle do not include it.

```sh
uv sync --locked
uv build --package glitch --wheel --out-dir dist
uv venv --python /usr/bin/python3.12 /path/to/release/backtest-venv
uv pip install --no-deps --python /path/to/release/backtest-venv/bin/python dist/glitch-*-cp312-abi3-*.whl
/path/to/release/backtest-venv/bin/python -I -c 'from glitch.sandbox._feeds import backtest; from glitch._native import ping; assert ping() == "pong"'
```

Install the release and its venv at their final paths and keep them read-only
to the service. In the existing `glitch-feeds.service` configuration, set
`Environment=GLITCH_BACKTEST_PYTHON=/path/to/release/backtest-venv/bin/python`.
The worker launches that absolute path with an empty environment and isolated
Python. The strategy only runs in Bubblewrap. Closing the supervisor's stdin
lease on cancellation or server exit signals its existing process-group
teardown. The worker allows two seconds for cleanup before forcing an
unresponsive supervisor to exit. Use the existing SQLite journal for terminal
states and global trial counts.

Retain these settings in the feeds unit. Substitute the current archive root
for `/path/to/data` (and retain any separately designated mock data root).

```ini
[Service]
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=read-only
PrivateTmp=yes
ReadWritePaths=/path/to/data
KillMode=control-group
Environment=GLITCH_BACKTEST_PYTHON=/path/to/release/backtest-venv/bin/python
```

The supervisor's temporary files use the service's private `/tmp`. The installed
wheel and the native extension need read access only. On the local Ubuntu
24.04 host, a Bubblewrap namespace probe reached exec from the shell and
with only `NoNewPrivileges=yes`. The combined deployed profile blocked it.
Separate transient units reproduced the denial with each of
`ProtectSystem=strict`, `ProtectHome=read-only`, and `PrivateTmp=yes`.
Keep those settings enabled and leave the deployed runner disabled on this
host until it passes the tests below. The probe does not establish which
underlying host control denied Bubblewrap. An executable-specific AppArmor
policy and user-manager scope support are deployment prerequisites. No unit
setting that resolves the denial while preserving the deployed protections
has been verified.

Build the feeds test executable with `cargo test --locked -p glitch-feeds --no-run`.
Run it under a temporary user unit with the identical settings above and a
disposable writable archive directory. Set `TMPDIR` to that directory, and
invoke the executable with `--ignored breakout_trial_runs_in_sandbox`. This
exercises draft creation, the queue, the real Bubblewrap/native runner and
persisted mock results. Also run the required sandbox suite above under the
same profile. A failing check leaves deployment verification outstanding.

## Backtest radar metrics

The feeds API reports eight axes in `summary.metrics` for newly completed trials.
Each axis carries the raw value, its unit, fixed bounds, a score and an
unavailability reason. Percent values and bounds are fractions (0.25 is 25%).
Scores interpolate linearly from 0 to 1 and clip to that interval. Drawdown
reverses this scale. The bounds are display choices independent of trial history
and are not research gates.

| Axis | Calculation | Raw bounds |
| --- | --- | --- |
| Net return | Final equity divided by initial equity, minus one | −25% to 25% |
| Maximum drawdown | Largest positive peak-to-trough loss fraction in recorded equity | 0% to 30%, inverted |
| Sharpe | Mean hourly simple return divided by sample standard deviation, scaled by √8760 | −1 to 3 |
| Sortino | Mean hourly simple return divided by RMS of negative returns (zero for other hours), scaled by √8760 | −1 to 4 |
| Calmar | Geometrically annualized net return divided by maximum drawdown | −1 to 3 |
| Win rate | Strictly profitable completed round trips divided by all completed round trips | 0% to 100% |
| Profit factor | Sum of winning net PnL divided by absolute sum of losing net PnL | 0 to 3 |
| 2× fee return | Net return minus one additional copy of recorded fill fees divided by initial equity | −25% to 25% |

Equity starts with initial cash and advances one point per completed UTC hour.
Sharpe and Sortino use a zero hourly target. Sharpe, Sortino and Calmar need at
least two hourly returns. Short-window annualizations can be extreme. Trade
ratios use native closed PnL, including the entry and exit costs and any funding
charged to the trade. A breakeven is included in the win-rate denominator. The
2× fee scenario holds sizing, fills and funding fixed and measures the effect of
fees alone. It does not resimulate fills or sizing under a new fee schedule.

Undefined axes have null value and score with a reason. Older results without
the array retain their original summary.
