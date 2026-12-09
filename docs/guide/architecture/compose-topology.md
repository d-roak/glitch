---
title: Compose topology
description: Map the feeds, Lab, strategy runner, and optional operator terminal to their networks and volumes.
order: 5
---

```text
Trusted proxy network -> feeds (8080) -> feeds-data
                   |        |
                   |        +-- shared Unix socket -- strategy-runner (no network)
                   v
                   Lab (8080, opt-in) -> lab-data (read-only)

Operator -> terminal (8443) -> internal network -> terminal-broker -> Docker daemon
```

| Service | Role and reach |
| --- | --- |
| `feeds` | Serves the feeds dashboard and API, runs sync jobs and supervises paper replay. Uses the default network for public data in real mode and joins the trusted proxy network with the overlay. |
| `lab` | Optional read-only research viewer under the `lab` profile. With the proxy overlay it joins only the trusted proxy network. |
| `strategy-runner` | Evaluates dashboard strategy code. Its only shared volume carries the Unix socket, mounted read-only in the runner. |
| `terminal` and `terminal-broker` | Optional operator HTTPS interface and broker. The broker connects to the Docker daemon for permitted container shells. Treat it as trusted operator infrastructure. |

Base Compose publishes zero host ports. The terminal overlay publishes one listener on loopback by default. Feeds and Lab default to mock mode with synthetic inputs. Real Lab mode reads an operator-provisioned snapshot.

See [dashboard deployment](../../container-deploy.md) and [terminal configuration](../../../deploy/terminal/README.md).
