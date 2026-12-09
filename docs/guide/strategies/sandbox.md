---
title: Sandbox and look-ahead
description: Read evaluation limits and locate the first signal changed by a shorter history.
order: 30
---

# Sandbox and look-ahead

| Limit | Budget |
| --- | --- |
| Evaluation | 12 seconds wall time after the runner connects, with a separate 13-second connection deadline |
| Worker CPU | 2 CPU seconds |
| Memory | 128 MiB worker virtual address space and 128 MiB runner cgroup, with no swap |
| Input | 4 MiB serialized, 2–10,000 hourly candles, up to 10,000 funding events and 65,536 source characters |
| Worker output | One protocol byte plus one signed byte per candle. Extra standard output can invalidate the result. |
| Supervisor | 130 seconds for archive reads, full-window and prefix evaluations, and paper replay |
| Stored replay result | 512 KiB before the enclosing report |

The worker runs without network access or writable storage. Treat errors as failed trials. Use the dashboard run error and log for diagnostics. See the [sandbox design](../../strategy-sandbox.md) for deployment details.

The supervisor compares the full result with fresh evaluations on prefixes. For `n` candles it uses the distinct lengths `max(1, n // 4)`, `n // 2`, `3 * n // 4`, and `n - 1`. Each prefix drops funding at or after the last included candle's end. It stops at the first differing signal.

**Lookahead check failed at bar 3 on replay of 6 bars** means the fourth signal differed on a replay using the first six candles. Inspect the inputs used to calculate the fourth signal. A full-window average, the final candle, or funding from after the decision can change an earlier signal. A mismatch can also come from nondeterminism. Agreement covers only the cutoffs sampled.
