---
title: Strategy sandbox
description: Understand what dashboard-authored Python can reach, what the system trusts, and what a container escape could expose.
order: 7
---

```text
Trusted feeds supervisor                   Isolated runner
archive + draft -> one-job Unix socket -> disposable Python worker
paper replay    <- validated signals   <- worker output
```

| Question | Boundary |
| --- | --- |
| What does Python receive? | Draft source, parameters, and selected hourly rows. Feeds accepts one signal of −1, 0, or 1 per candle. For 100 candles, the full response must contain exactly 100 signals. Feeds also compares sampled prefixes and rejects disagreements. |
| What is isolated? | The runner has no network and no archive, database, secret, or Docker socket mounts. Each evaluation gets a fresh runner lifetime. The worker starts with an empty environment under filesystem, syscall, and resource limits. |
| What is trusted? | The feeds supervisor, runner image and supervisor, Docker daemon, Linux kernel, and host operator. Authored Python is treated as hostile. Rust owns the paper fills and accounting. |
| What could an escape expose? | A worker that breaks its own restrictions could reach what the runner can access. An escape through the shared host kernel could reach other containers, feeds archives and databases, host files, credentials, or the Docker daemon. |

Prefix agreement covers the sampled cutoffs. The worker can still observe clocks and some metadata on the shared host. See the [sandbox design and threat model](../../strategy-sandbox.md) and [deployment isolation](../../container-deploy.md#isolation-and-rollback).
