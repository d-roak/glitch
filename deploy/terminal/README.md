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
- Set `TERMINAL_ALLOWLIST` to exact Docker names separated by commas. An
  empty list enables zero containers. Use ordinary running Linux containers
  with `/bin/sh`. The target image needs no rebuild or terminal-specific
  configuration. Docker Engine API v1.44 and its native PTY are sufficient
  on Linux 6.8 x86-64.
- Link to `/?container=<exact-name>` on the terminal origin to preselect a
  container from the allowed running inventory. A scoped link shows only
  that container, with Connect disabled if it is unavailable. The terminal
  without a container in the URL shows the full allowed inventory. The broker
  checks the name and target again when the operator clicks Connect.
- Docker tmpfs mounts and ordinary local volumes are allowed. The broker
  inspects each volume and requires the built-in local driver with no driver
  options. This rejects local-driver volumes backed by host binds or network
  filesystems. Bind mounts are disabled by default. To permit one, list its
  exact absolute host source in `TERMINAL_BIND_SOURCES` as a comma-separated
  list. Only private propagation is allowed. Review the source and its
  descendants for host data, sockets, nested mounts and symlinks before
  approving it.
- The stock Caddy image has no maintained built-in limiter for failed Basic
  Auth attempts. This overlay does not throttle password guesses. The
  community [rate-limit module](https://github.com/mholt/caddy-ratelimit/issues/82)
  requires a custom Caddy build and tracks requests, with failure-only Basic
  Auth limiting an open feature request. Keep the listener on an
  operator-only network.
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

The broker requests a native Docker PTY against the inspected container ID.
It always starts `/bin/sh` with `Privileged: false`. Docker applies the
container's configured user, environment, working directory and runtime
permissions. A root container gives the operator a root shell inside it.
The shell can read or change data, including mounted data, and reach services
where the container has access. Allowlisting a target grants that access to
trusted operators. Keep credential-bearing and control-plane containers off
the list. The broker excludes terminal infrastructure and socket proxies by
name or Compose service and rejects privileged targets, host/shared namespaces, added capabilities or device grants, missing default
path protections, and security options outside the default profile and
the accepted no-new-privileges settings. Direct Docker and containerd socket
paths are rejected. It exposes inventory,
interactive exec, and PTY resize. It has no container lifecycle or file APIs.

Four attached or opening sessions can occupy the broker at once. User input
resets the five-minute idle timer. The maximum session length is thirty
minutes. Operators can shorten those limits with `TERMINAL_IDLE_SECONDS` and
`TERMINAL_MAX_SECONDS`. Disconnect, timeout and broker shutdown close the
attachment and release its slot. The broker does not confirm shell or
descendant exit. Commands can continue running until the target restarts,
and closing the terminal does not undo changes made in the container.

Audit records pair a start event with an end event by session ID. They
include the operator, container, timestamps and termination reason.
Keystrokes and output are excluded. A hard crash can leave a start without
an end. Route service logs to the operator's audit sink.

CI tests the access boundary and runs the terminal against a stock Alpine
container. The smoke test checks authentication, exact Origin, root and
writable target access, PTY resize, and attachment closure on disconnect,
idle timeout, maximum duration and broker SIGTERM.
