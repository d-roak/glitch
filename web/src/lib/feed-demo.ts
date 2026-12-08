import { jobActive } from "./feed-types.ts"
import type { Dashboard, Feed, FeedDetail, HealthEntry, Job } from "./feed-types.ts"

const close = Date.parse("2026-12-08T12:00:00Z")

const feeds: Feed[] = [
  {
    feed: { id: "binance-btc", venue: "Binance", source: "Vision archive", instrument: "BTCUSDT", dataset: "Candles", interval_minutes: 5, fetcher: "demo" },
    status: "complete", covered_count: 8640, expected_count: 8640, follow_state: "live", last_bucket_end: close,
    data_age_seconds: 4, ingest_latency_p50_ms: 1820, ingest_latency_p95_ms: 2420, source_rtt_ms: 201,
  },
  {
    feed: { id: "binance-eth", venue: "Binance", source: "Vision archive", instrument: "ETHUSDT", dataset: "Candles", interval_minutes: 5, fetcher: "demo" },
    status: "syncing", covered_count: 5184, expected_count: 8640, follow_state: "lagging",
    last_bucket_end: close - 1_200_000, data_age_seconds: 1204, lag_intervals: 4,
    ingest_latency_p50_ms: 2400, ingest_latency_p95_ms: 4900, source_rtt_ms: 311,
  },
  {
    feed: { id: "coinbase-btc", venue: "Coinbase", source: "Exchange archive", instrument: "BTC-USD", dataset: "Candles", interval_minutes: 60, fetcher: "demo" },
    status: "partial", covered_count: 352, expected_count: 720, follow_state: "not following",
    last_bucket_end: close - 7_200_000, data_age_seconds: 7204,
  },
  {
    feed: { id: "binance-sol", venue: "Binance", source: "Vision archive", instrument: "SOLUSDT", dataset: "Candles", interval_minutes: 5, fetcher: "demo" },
    status: "empty", covered_count: 0, expected_count: 8640, follow_state: "not following",
  },
  {
    feed: { id: "coinbase-btc-trades", venue: "Coinbase", source: "Public recording", instrument: "BTC-USD", dataset: "Trades", interval_minutes: 1, fetcher: "demo" },
    status: "failed", covered_count: 9504, expected_count: 43200, follow_state: "stalled",
    last_bucket_end: close - 100_080_000, data_age_seconds: 100084,
    ingest_latency_p50_ms: 7200, ingest_latency_p95_ms: 10800, source_rtt_ms: 420,
    error: "Demo archive checksum mismatch.",
  },
  {
    feed: { id: "coinbase-eth-trades", venue: "Coinbase", source: "Public recording", instrument: "ETH-USD", dataset: "Trades", interval_minutes: 1 },
    status: "no-fetcher", covered_count: 3024, expected_count: 43200, follow_state: "n/a",
    retention_limited: true, no_fetcher_reason: "Historical trades are outside this archive’s retention window.",
  },
  {
    feed: { id: "coinbase-sol-book", venue: "Coinbase", source: "Public recording", instrument: "SOL-USD", dataset: "Book snapshots", interval_minutes: 1 },
    status: "partial", covered_count: 1296, expected_count: 43200, follow_state: "not following",
    stale: true, last_bucket_end: close + 600_000, clock_skew: true,
  },
]

export function createDemo(now: () => number) {
  const started = now()
  const simulated: Array<{ job: Job; started: number }> = []
  const initial: Job[] = [
    { id: 12, feed: "binance-eth", period: "30d", state: "running", buckets_done: 8, buckets_total: 10 },
    { id: 11, feed: "coinbase-btc-trades", period: "30d", state: "failed", buckets_done: 2, buckets_total: 10, error: "Demo archive checksum mismatch." },
    { id: 10, feed: "binance-btc", period: "30d", state: "done", buckets_done: 10, buckets_total: 10 },
  ]
  function jobs(): Job[] {
    const current = now()
    return [
      ...simulated.map(({ job, started }) => {
        if (job.state === "cancelled") return job
        const done = Math.min(10, Math.floor((current - started) / 900))
        return { ...job, buckets_done: done, state: done === 10 ? "done" : done > 0 ? "running" : "queued" } satisfies Job
      }),
      ...initial.map((job) => {
        if (job.id !== 12 || !jobActive(job) || current - started < 180_000) return job
        return { ...job, state: "done", buckets_done: job.buckets_total } satisfies Job
      }),
    ]
  }

  return {
    dashboard(period: string): Dashboard {
      const currentJobs = jobs()
      const rows = feeds.map((row): Feed => {
        const job = currentJobs.find((entry) => entry.feed === row.feed.id && jobActive(entry))
        if (job) return { ...row, status: "syncing" }
        return row.status === "syncing" ? { ...row, status: "partial" } : row
      })
      const stalled = rows.filter((row) => row.follow_state === "stalled").map((row): HealthEntry => ({
        id: row.feed.id, follow_state: "stalled", data_age_seconds: row.data_age_seconds,
      }))
      return { feeds: rows, jobs: currentJobs, stalled, period, notice: "DEMO DATA", calendarOnly: false, canCancel: true }
    },
    detail(id: string): FeedDetail {
      const row = feeds.find((entry) => entry.feed.id === id)
      if (!row) throw new Error("Feed was not found.")
      const detail: FeedDetail = { ...row, jobs: jobs().filter((job) => job.feed === id) }
      if (id === "binance-eth") {
        detail.buckets = { gaps: Array.from({ length: 10 }, (_, index) => close / 60_000 - (13 - index) * 5) }
        detail.quarantine = ["Archive part 03 had a checksum mismatch."]
        detail.freshness_history = [
          [2800, 4], [2600, 11], [4100, 9], [3100, 6], [null, 3], [3600, 8], [4300, 5], [4500, 14], [4900, 1204],
        ].map(([latency, age], index) => ({ time_ms: close - (8 - index) * 10_800_000, ingest_latency_ms: latency, data_age_seconds: age }))
      }
      return detail
    },
    sync(id: string, period: string) {
      if (!feeds.some((row) => row.feed.id === id && row.feed.fetcher)) throw new Error("Feed has no fetcher.")
      const pending = jobs().find((job) => job.feed === id && job.period === period && jobActive(job))
      if (pending) return pending.id
      const job: Job = { id: 13 + simulated.length, feed: id, period, state: "queued", buckets_done: 0, buckets_total: 10 }
      simulated.unshift({ job, started: now() })
      return job.id
    },
    cancel(id: number) {
      const job = [...simulated.map((entry) => entry.job), ...initial].find((entry) => entry.id === id)
      if (!job || !jobs().some((entry) => entry.id === id && jobActive(entry))) throw new Error("Job is no longer active.")
      job.state = "cancelled"
    },
  }
}
