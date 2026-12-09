---
title: Reverse proxy and secrets
description: Authenticate users at the HTTPS proxy and keep upstream credentials within the trusted deployment boundary.
order: 20
---

| Host | Private upstream | Required upstream credential |
| --- | --- | --- |
| `glitch.example.net` | `glitch-feeds:8080` | Feeds proxy token |
| `lab.example.net` | `glitch-lab:8080` | Separate Lab proxy token |

- Terminate HTTPS and authorize every user at the proxy, including API callers.
- Preserve the original Host without a port. Forward Origin unchanged so feeds
  can enforce it. Remove any client-supplied `X-Glitch-Proxy-Token` and inject
  the correct value only on the upstream request.
- Store each token as 64 lowercase hexadecimal characters in its own file
  outside the repository and image build context. Compose binds file secrets
  into the container. A mode 0444 file inside an operator-only mode 0700
  directory lets UID 10001 read it while restricting host directory access.
- Exclude credentials from logs, responses, diagnostics and source control.
  Rotate the service file and proxy configuration together and recreate the
  affected service. Verify authorized requests succeed and unauthenticated
  requests fail before reopening access.
- Keep the proxy network limited to trusted peers. Upstream traffic on that
  bridge carries the token over cleartext HTTP. Keep the service ports off the
  host and signing credentials out of all these containers.
- Preserve the read-only roots, capability drops, no-new-privileges settings
  and resource limits from Compose. Keep the runner's network disabled and
  avoid adding mounts. Keep Docker access restricted to trusted operators
  and the optional terminal broker.

The [Compose deployment notes](../../container-deploy.md) describe the
proxy fixture and runtime isolation.
