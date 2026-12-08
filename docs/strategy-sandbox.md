# Dashboard strategy sandbox

The [feeds Compose deployment](container-deploy.md) starts a separate strategy
runner. A draft defines one Python class with a no-argument constructor and
`signal(batch, params)`. It returns one signed `array('b')` value per candle
using −1, 0, or 1. Prices and funding use `Decimal`.

## Job lifecycle

The trusted feeds supervisor reads the archive and sends only the selected
hourly rows, parameters and draft source. The channel is a Unix stream socket
in a dedicated named volume. Feeds creates a listener for each evaluation
and unlinks it immediately after accepting the runner. The runner mounts the
volume read-only and has no Docker API, archive, ledger, job database or
secret mounts. The project supports one feeds instance and one runner.

Docker starts the runner with networking disabled. Each lifetime accepts one
evaluation, whether it is the full window or a prefix, and then exits. Docker
restarts it with fresh process and network namespaces and fresh container
mounts. No evaluation shares a procfs mount with its predecessor. The trusted
runner waits until it has been up for at least 10.1 seconds to avoid Docker's
restart backoff. Feeds allows up to 13 seconds for each runner to connect and
12 seconds for each evaluation to respond. It fails the trial if any runner
is unavailable. The Rust service gives the full backtest supervisor 130 seconds,
including archive reads and native replay, so backtests can take longer than
a single evaluation.

The runner sends each evaluation to a disposable process over pipes. That
process inherits only those pipes and a null stderr, and starts with an empty
environment. The supervisor is PID 1 and disables dumpability before
accepting data. The worker shares its UID 10001, so the protection of PID 1
uses the kernel's non-dumpable process checks even when Yama is permissive.
There is no init wrapper or healthcheck process in the runner. Do not exec
other processes into a runner that can accept strategies. An allowlist
seccomp filter denies sockets, process creation and IPC before authored code
runs. Only read-only descriptor queries are allowed through `fcntl`, which
prevents the worker from using inherited pipes to direct asynchronous signals
at PID 1. Each worker requires Landlock ABI 3 or later and installs a
filesystem policy before loading the draft. It permits reads of the Python
runtime, system libraries and `/app`. The worker cannot open files or list
directories under `/proc`, `/sys` or `/etc` and cannot write to the filesystem.
The runner has no writable scratch, checks that `/tmp` is read-only, and masks
`/dev/mqueue` with a read-only mount. A closed socket cancels active work.
The runner has a 12-second job budget, and each worker has a two CPU second
limit. The Compose cgroup limits memory to 128 MiB with no swap, CPU to one
core, and PID count to 16. Per-worker limits also cap virtual address space,
file size and descriptors. Before accepting a job, the supervisor checks
the actual cgroup v2 memory, swap, CPU and PID limits, verifies loopback is
the only interface, and rejects a writable message-queue mount.

Inputs are limited to 4 MiB, 10,000 hourly candles and 65,536 source characters.
Feeds accepts only exact-length signal vectors. It checks prefixes at
roughly 25%, 50%, 75% and one bar before the end, deduplicating short histories
and excluding funding from each prefix's next open onward. It reports the first
mismatch and aborts. Agreement applies only to sampled cutoffs. The trusted
feeds supervisor compares the vectors and computes native paper fills and
metrics from the validated signals, caps its report, and leaves results in the existing journal with
`live_eligible: false`.

## Threat model and operations

Treat authored Python as hostile and the image, feeds supervisor, Docker
daemon, Linux kernel and host operator as trusted. Socket access is scoped
to the two services via the named volume. Keep the runner's default Docker
seccomp and host LSM profile enabled. A kernel-level escape could expose other
containers, including feeds archives, ledgers and the jobs database, as well
as host files, credentials or the Docker daemon. Containerization
does not provide a separate kernel. Landlock restricts file content and directory
enumeration. A metadata lookup can instantiate a procfs inode even without
write access. Each evaluation gets its own container mounts, and workers
cannot read shared cgroup counters. They can still observe clocks, their own
latency, and some metadata. The sampled comparison cannot establish causality
or rule out timing channels through the shared kernel or host. Use a dedicated
host or VM to limit the scope of a kernel escape.

From the same Compose project, `docker compose stop strategy-runner` disables
backtest execution while leaving feeds available. Restart it with
`docker compose up -d strategy-runner`. During each evaluation, the feeds
supervisor holds an exclusive lock on `/var/lib/glitch/strategy-runner.lock`
in the feeds data volume. Keep this lock file in place while feeds runs.
The runner cannot access it, even though read-only mounts permit file
locking on the shared socket volume. If the supervisor dies before accepting
the runner connection, the kernel releases the lock and the next evaluation
removes the orphaned socket. A busy lock, an unavailable lock file or an
unexpected file at the listener path fails the trial. Keep the socket volume
dedicated to these two services, with feeds as its sole writer. Keep the archive
volume on rollback.

CI builds both images and exercises the deployed mock HTTP path from draft to
persisted result. The same check asserts the actual runner cgroup limits, lack
of network and sensitive mounts, the restart boundary, seccomp and worker limits,
lookahead rejection, bounded output, timeout and missing-runner behavior.
CI attempts inode creation and timestamp changes while the full evaluation
uses CPU and memory. It verifies prefixes see unchanged metadata and cannot
read the cgroup counters. Another test primes metadata through `stat` in
`/proc`, `/proc/sys` and `/sys` and checks that feeds still rejects the biased
signal. CI also checks read and write denial on a test-only mount and proves
a blocked Landlock syscall prevents execution.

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
