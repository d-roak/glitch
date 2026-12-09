---
title: Deploy with Compose
description: Validate the Compose configuration and choose which paper research services to run.
order: 10
---

Glitch is for research and paper replay. Live eligibility is false. Start
from a reviewed checkout and keep the same Compose project name and file
order across upgrades so the services reuse the intended volumes.

| Service | Image build | Mode and storage |
| --- | --- | --- |
| Feeds | `deploy/feeds.Dockerfile`, target `feeds` | Default `mock` serves synthetic data and writes under `feeds-data/mock/`. Explicit `real` uses public feeds and writes under `feeds-data/real/`. |
| Strategy runner | `deploy/strategy-runner.Dockerfile` | Paper replay over the shared Unix socket. No network. |
| Lab | Same Dockerfile as feeds, target `lab`, opt-in `lab` profile | Default `mock` serves an image-seeded synthetic snapshot. Explicit `real` requires a valid snapshot on read-only `lab-data` at startup. |

Compose builds these images from the checkout. The base stack publishes zero
host ports. For HTTPS access, add the proxy overlay. Feeds stays on the project
bridge and joins the external proxy network as `glitch-feeds`. Lab joins only the
external proxy network as `glitch-lab`. Create or select that trusted network
before starting services.

Validate the merged mock configuration from the checkout:

```sh
GLITCH_PROXY_NETWORK=private-proxy \
GLITCH_FEEDS_HOST=glitch.example.net \
GLITCH_LAB_HOST=lab.example.net \
GLITCH_FEEDS_PROXY_TOKEN_FILE=/dev/null \
GLITCH_LAB_PROXY_TOKEN_FILE=/dev/null \
GLITCH_FEEDS_MODE=mock GLITCH_LAB_MODE=mock \
docker compose -f compose.yaml -f deploy/proxy.compose.yaml --profile lab config --quiet
```

This checks Compose parsing. The empty fixture files cannot authenticate a
service. For runtime setup, provision separate tokens, configure the
[HTTPS proxy](proxy.md), and use the startup procedure in the
[Compose deployment notes](../../container-deploy.md). Leave the Lab profile
disabled if you only need feeds. Mock mode exercises the service with synthetic
inputs and supplies no evidence about live markets.
