---
title: "Backfill and coverage"
description: "Use the Archive view to compare expected buckets with timestamp evidence."
order: 30
---

# Backfill and coverage

1. Open **Archive**, choose a UTC month, and select a dataset. Inspect its
   start, interval, and coverage before using it. For a supported fetcher,
   **Sync** queues eligible backfill work for that month.
2. Check gaps and the job result together. An empty or unpublished source
   window may leave gaps. An old requested start date is a collection bound.
3. Preserve validated outputs, accompanying provenance, and job evidence.
   For offline studies, pin the input version available by the decision time.

Registry coverage counts observed buckets against expected buckets. Sessions
use configured UTC weekdays and aligned minute boundaries. A derived bucket
needs every constituent parent bucket. A missing static file contributes
zero buckets. A malformed file produces a coverage error.

The [seed registry](../../../config/data-feeds.toml) declares archived
Hyperliquid crypto and RWA candles and Coinbase spot backfills. A declared
archive path is inventory metadata. Local coverage depends on the files
present. [Series quality](../../archived-series.md) is a separate offline
validation gate for explicitly supplied archives.

For event-level evidence, see the [tick archive](../../ticks.md) and
[Polymarket archive](../../polymarket-archive.md). A count of occupied
buckets cannot establish continuous tick or book coverage.
