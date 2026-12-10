---
title: Backups, restore and rollback
description: Keep the archive and research evidence together and validate recovery before switching the viewer or feeds service.
order: 40
---

| Volume | Recovery scope |
| --- | --- |
| `feeds-data` | Preserve both mode directories. Keep each archive, jobs database and research registry together. Real feeds default to `registry.sqlite3` beside `jobs.sqlite3`. Mock feeds use `mock-research.sqlite3`. |
| `lab-data` | Preserve the settled viewer snapshot and sibling `artifacts/` together. |
| `terminal-tls` | If the terminal is enabled, protect this backup as private key material. |
| `strategy-socket` | Runtime socket. Recreate it as part of service startup. |

For a whole-volume backup, stop writers and keep a dated copy of the complete
volume, preserving ownership and permissions. Record the source revision, mode
and project name with the backup. Store the copy separately from the service's
disk. For a live registry-only snapshot use the documented
[Lab export procedure](../../dashboard-research-evidence.md). The export
verifies the registry and copies only its database. Retain the referenced
artifacts separately.

Restore into fresh volumes first. Check that UID 10001 can access the files,
that the registry and artifacts load, and that expected paper jobs and evidence
are present. Keep the original volumes until the restore has been checked.
Deploy updated images from a reviewed revision after backing up. Keep the prior
revision and image set available. If validation fails, stop the affected services
and use the previous reviewed image set with compatible data. If it needs older
data, restore the corresponding backup to fresh volumes before switching.
