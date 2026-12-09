---
title: Incident runbooks
description: Triage unhealthy services, exhausted disks, an unavailable runner and damaged SQLite state.
order: 60
---

| Incident | First actions | Recovery check |
| --- | --- | --- |
| Service unhealthy | Identify the failing probe and whether the internal listener or only the HTTPS proxy fails. Check Host, mode, token mount readability and proxy token injection without displaying token values. For real Lab, check the snapshot and artifacts. | Verify authorized HTTPS access and confirm the expected mode. |
| Disk full | Pause writers and image builds. Identify whether bytes or inodes ran out. Free space by moving verified backup copies or removing reviewed disposable build cache. Preserve named data volumes and evidence. | Check free space, restart writers and confirm the next expected archive or paper job write completes. |
| Runner down | Check the runner container state and the shared socket mount. Keep the runner isolated. Review the failed job and registry evidence before submitting a fresh paper replay. | Submit a known disposable replay in mock mode and confirm it completes. |
| Corrupted SQLite journal | Stop writers. Preserve the affected database directory, including journal, WAL and shared-memory sidecar files if present. Keep the original copy for investigation. Use a settled backup and restore the related data together. | Check the restored copy offline before restarting writers. Confirm the application loads the expected records and artifacts. |

See [capacity and monitoring](monitoring.md) for identifying resource pressure
and [backups and restore](recovery.md) for volume boundaries. The mock
[container smoke test](../../../deploy/check-feeds-container.sh) exercises
runner loss and recovery with a disposable project.
