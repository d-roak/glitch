---
title: Container inventory and terminal
description: Understand the dashboard's admin gateway dependency and the optional terminal's Docker access.
order: 30
---

| Component | Reach |
| --- | --- |
| Dashboard container views | Query the admin gateway for container inventory, logs and terminal configuration under `/api/system/`. The gateway forwards these to the [read-only container service](../../container-dashboard.md) with a shared secret. The base and proxy Compose files supply neither the gateway nor that service. |
| Terminal | Separate HTTPS origin, loopback listener by default. Serves the UI, checks operator credentials and forwards broker requests on the internal network. Its TLS volume holds CA and leaf keys. |
| Terminal broker | Internal network and Docker socket. Lists eligible running targets and starts an interactive shell in an explicitly allowlisted container. A read-only socket bind still grants Docker API access. |
| Target shell | Runs as the configured container user and inherits the target's mounts, environment and network access. |

The terminal Compose file can run standalone or as an overlay. In an overlay,
set `GLITCH_TERMINAL_BUILD_CONTEXT` to `./deploy/terminal` relative to the root
Compose file. Configure the admin gateway's terminal lookup to return the
separate terminal origin. The [terminal operator notes](../../../deploy/terminal/README.md)
describe the origin, password hash, shared key and client CA setup.

Keep the listener on an operator-only network. An empty allowlist permits zero
targets. Keep credential-bearing and control-plane containers off the list, and
keep bind mounts disabled unless their contents have been reviewed. The default
limits allow four concurrent opening or attached sessions, five minutes idle
and thirty minutes total. Closing the attachment does not confirm the command
inside the target exited. Review paired broker session start and end records.
