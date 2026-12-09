---
title: Capacity and monitoring
description: Watch service health, archive growth, Docker storage and runner availability independently.
order: 50
---

| Signal | What to watch |
| --- | --- |
| Service health | Feeds probes `/api/health` and Lab probes `/api/lab/studies` with their configured Host and token. Check separately through the HTTPS proxy to detect routing and auth failures. In real mode inspect public feed freshness independently. |
| Runner | Track failed or stuck paper jobs and runner restarts. The runner has no Compose health check and logging is disabled. A healthy feeds HTTP response alone gives no runner verdict. |
| Disk | Watch free bytes and inodes on the filesystems holding volumes, logs, images and build cache. Track daily archive growth and backup size. Review cache usage before cleanup. |
| Memory | Watch host memory and container restarts or OOM exits during builds and replays. The runtime limits are separate from build resource use. |

From the checkout, these host commands show filesystem and memory totals:

```sh
df -h .
df -i .
free -m
```

The two disk readings apply to the checkout filesystem. Check the Docker data
filesystem separately if it differs. As a sizing example, feeds (1024 MiB),
runner (128 MiB) and Lab (512 MiB) have a combined configured limit of
1664 MiB. Add capacity for the host, proxy, builds and optional terminal services.

As an operator practice, schedule builds, backup drills and routine cleanup
during quiet hours. Route persistent service failures, low disk space and
evidence integrity failures to an alert channel that remains active overnight.
