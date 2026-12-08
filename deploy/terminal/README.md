# Container terminal

Add `compose.terminal.yaml` to the Glitch Compose project when the operator
wants interactive access. The overlay also runs standalone for isolated
testing. When combining files, set `GLITCH_TERMINAL_BUILD_CONTEXT` to
`./deploy/terminal` relative to the first Compose file, or set an absolute path.
No dashboard code needs to change. Point the admin gateway's existing
`GET /api/system/terminal` response to the dedicated HTTPS origin.

## Operator configuration

- Set `TERMINAL_HOST` to the dedicated hostname, `TERMINAL_ORIGIN` to its
  canonical HTTPS origin including any non-default port, and
  `TERMINAL_WS_ORIGIN` to the same origin with the `wss` scheme. The host
  binding defaults to `127.0.0.1:8443`. Set `TERMINAL_BIND` and
  `TERMINAL_PORT` if needed. Keep this on an operator-only network.
- Generate a unique 32-byte random key in lowercase hex for
  `TERMINAL_SHARED_KEY` and a Caddy password hash for
  `TERMINAL_PASSWORD_HASH`. Compose env files should quote the password hash
  with single quotes to preserve dollar signs. Provision both through protected
  operator configuration. The Basic Auth username is `operator` and appears
  in audit logs. Use a dedicated password.
- The terminal serves TLS using a Caddy internal CA. Trust that CA only using
  the operator's approved client trust procedure. The CA and leaf keys are
  persisted in the terminal-only `terminal-tls` volume.
- Set `TERMINAL_ALLOWLIST` to exact Docker names separated by commas and label
  each approved target `io.glitch.terminal=allow`. With either authorization
  missing, a target is unavailable. Use isolated, disposable, credential-free
  Linux targets with `/bin/sh` and the supervisor installed at
  `/usr/local/bin/glitch-terminal-session-v3`. Rebuild images carrying the
  earlier supervisor before enabling the terminal. The reference
  `target.Dockerfile` builds a static supervisor. Copy that build stage into
  other trusted target images at build time. Keep the executable root-owned
  and set the target user to an explicit numeric nonzero UID and GID.
  Leave supplemental group overrides unset.
  Run with a read-only root filesystem (`read_only: true` in Compose
  or `--read-only` with Docker).
  The Docker host must enable Landlock signal scoping (ABI 6, available since
  Linux 6.12) and permit the Landlock syscalls under its runtime profile.
  The supervisor refuses shell startup when it cannot apply that scope.
  Use private PID, IPC, cgroup and UTS namespaces. Set `cgroup: private` in
  Compose or `--cgroupns private` with Docker. Keep the terminal, broker and
  Docker proxies unlabeled.
- To disable access, take down the terminal and broker services. Keep the
  terminal TLS volume if reusing the CA later. Removing a target from the
  allowlist requires restarting the broker and closes sessions at the gateway.

## Threat model

The browser reaches Caddy over TLS on a separate origin. Caddy authenticates
the operator before serving either the UI or the broker routes, replaces the
internal auth and identity headers, and removes Basic Auth credentials before
proxying. Its runtime log filter removes the shared-key header.
Only the broker sees the Docker socket. Its private HTTP listener
also requires the shared key and its WebSocket upgrade requires the exact
configured Origin. A non-browser client with both credentials can set Origin,
so Origin is a browser isolation check. The terminal and broker are part of
the trusted computing base. A compromise of the terminal can impersonate the
operator at the broker and compromise of the broker can control the daemon.
A read-only bind of the Unix socket does not make the Docker API read-only.

The broker starts a fixed supervisor against the inspected container ID.
The supervisor runs a fixed interactive shell as the target image's default user
with Linux's no-new-privileges bit set.
The shell and its descendants enter a Landlock signal domain. The supervisor
stays outside that domain so the kernel blocks shell signals to it while
allowing the supervisor to terminate descendants. The supervisor also marks
itself non-dumpable to protect its process descriptors.
Docker attaches the supervisor over pipes. The shell's own PTY is the only
controlling terminal in the session. A native seccomp filter on x86-64 or
arm64 restricts resource-limit operations from the shell to the calling
process. The supervisor opens its process enumeration descriptor before
launching the shell and reuses it through cleanup.
The shell inherits the target's
environment, working directory, filesystem, and network. An operator can
read anything that user can access and write or connect wherever that user
has permission. Even an unprivileged research shell could alter datasets or
send data over its network. A shell in a signer, admin gateway, proxy, or
execution container could reveal credentials or change runtime state. Such
containers must never be enabled. The broker requires Docker's isolation
fields and rejects mounts including Docker tmpfs mounts, privilege, added
capabilities, device grants and cgroup rules, missing path protections, security profile overrides, and
host or shared namespaces. It requires a numeric non-root user and group and a
read-only root filesystem. Operators still assess network reachability,
image contents, and application permissions. A disposable networkless target offers the
smallest reach. Shell users are trusted operators and can affect workloads
inside the target boundary, including disrupting its processes.

Four broker sessions can be open at once, including sessions in cleanup.
User input resets the five-minute idle timer. The maximum session length is
thirty minutes. Operators can shorten those limits with
`TERMINAL_IDLE_SECONDS` and `TERMINAL_MAX_SECONDS`. Disconnect, timeout and
broker shutdown tell the in-container supervisor to kill and reap the shell
tree. The supervisor adopts orphaned descendants, including commands that
leave the PTY or start a new process group. An independent heartbeat lease
also triggers cleanup when the broker disappears. If Docker cannot confirm
exit, including when exec inspection reports the exec as missing, the broker
refuses new sessions until restarted. Before restarting
after an unconfirmed cleanup, inspect the target and stop it if needed.
The supervisor governs its descendants. Work delegated to an already-running
service runs under that service's own lifetime.

Known limit: cleanup is not guaranteed against a deliberate terminal user.
One who kills or hangs the supervisor can leave processes running in the
target container until that container restarts. If the broker cannot confirm
exit it refuses new sessions, but restarting the broker clears the refusal
without removing those processes.

Audit records pair a start event with an end event by session ID. They
include operator, container, timestamps, termination reason and cleanup
status. Keystrokes and output are excluded. Graceful shutdown drains active
sessions. A hard crash can leave a start without an end. Route service logs
to the operator's audit sink.

The access boundary is covered by the broker rejection tests and a Compose smoke
test using a disposable networkless Alpine target. The latter verifies
authentication, WebSocket upgrade rejection, PTY resize, and descendant
cleanup on disconnect, idle timeout, maximum duration and broker SIGTERM.
It also checks that the shell cannot signal the supervisor, change its file
descriptor limit or target it with a terminal-generated quit signal.
