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
  targets with `/bin/sh`. Keep the terminal, broker, and any Docker proxy
  unlabeled. A stopped, renamed, replaced without opt-in, or unsafe container
  is excluded on the next request.
- To disable access, take down the terminal and broker services. Keep the
  terminal TLS volume if reusing the CA later. Removing a target from the
  allowlist requires restarting the broker and closes sessions at the gateway.

## Threat model

The browser reaches Caddy over TLS on a separate origin. Caddy authenticates
the operator before serving either the UI or the broker routes, replaces the
internal auth and identity headers, and removes Basic Auth credentials before
proxying. Only the broker sees the Docker socket. Its private HTTP listener
also requires the shared key and its WebSocket upgrade requires the exact
configured Origin. A non-browser client with both credentials can set Origin,
so Origin is a browser isolation check. The terminal and broker are part of
the trusted computing base. A compromise of the terminal can impersonate the
operator at the broker and compromise of the broker can control the daemon.
A read-only bind of the Unix socket does not make the Docker API read-only.

The broker builds a fixed, non-privileged interactive shell request against
the inspected container ID. The shell uses the target image's default user,
environment, working directory, filesystem, and network. An operator can
read anything that user can access and write or connect wherever that user
has permission. Even an unprivileged research shell could alter datasets or
send data over its network. A shell in a signer, admin gateway, proxy, or
execution container could reveal credentials or change runtime state. Such
containers must never be enabled. Broker checks exclude mounted, privileged,
device-enabled and host/shared namespace targets, but do not validate network
reachability, image provenance, secrets baked into an image, or application
permissions. A dedicated disposable target with no network offers the
smallest reach. Shell users are trusted operators and can affect workloads
inside the target boundary, including disrupting its processes.

Four broker sessions can be open at once. User input resets the five-minute
idle timer and the browser channel closes after thirty minutes regardless of
input. These limits close the attach stream. Programs that deliberately
detach from the PTY may outlive it. Audit records include operator name,
container, session start and end, and termination reason. The broker does not
log terminal input or output. A hard broker or host crash can lose the final
audit record. Route Docker service logs to the operator's audit sink.

The access boundary is covered by the broker rejection tests and a Compose smoke
test using a disposable networkless Alpine target. The latter verifies
authentication, cross-origin rejection, opening a real PTY, a resize, and
the audit identity.
