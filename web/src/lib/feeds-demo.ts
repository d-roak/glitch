import { dateRange } from "./feed-period.ts"
import type { DatasetDetail, DatasetSummary, FeedDetail, FeedList, FeedStatus, FeedSummary, FollowState, HealthEntry, Job } from "./feeds-api.ts"

const minute = 60_000
const rangeStart = "2024-01-01"

interface Example {
  id: string
  venue: string
  source: string
  instrument: string
  interval: number
  status: FeedStatus
  follow: FollowState
  coverage: number
  age: number | null
  fetcher: boolean
  latency?: [p50: number, p95: number, rtt: number]
  error?: string
}

const examples: Example[] = [
  { id: "archive-eth-1h", venue: "binance", source: "Binance Spot", instrument: "ETHUSDT", interval: 60, status: "stale", follow: "n/a", coverage: 0.4, age: 172800, fetcher: false },
  { id: "binance-btc-1m", venue: "binance", source: "Binance Spot", instrument: "BTCUSDT", interval: 1, status: "complete", follow: "live", coverage: 1, age: 48, fetcher: true, latency: [2130, 3010, 185] },
  { id: "coinbase-eth-5m", venue: "coinbase", source: "Coinbase Exchange", instrument: "ETH-USD", interval: 5, status: "partial", follow: "lagging", coverage: 0.62, age: 840, fetcher: true, latency: [2560, 4750, 220] },
  { id: "hyperliquid-sol-1h", venue: "hyperliquid", source: "Hyperliquid Info", instrument: "SOL", interval: 60, status: "syncing", follow: "not following", coverage: 0.8, age: 4200, fetcher: true },
  { id: "binance-doge-15m", venue: "binance", source: "Binance Spot", instrument: "DOGEUSDT", interval: 15, status: "empty", follow: "not following", coverage: 0, age: null, fetcher: true },
  { id: "coinbase-btc-1m", venue: "coinbase", source: "Coinbase Exchange", instrument: "BTC-USD", interval: 1, status: "failed", follow: "stalled", coverage: 0.35, age: 5400, fetcher: true, latency: [7310, 12500, 465], error: "Source request timed out." },
  { id: "hyperliquid-hype-15m", venue: "hyperliquid", source: "Hyperliquid Info", instrument: "HYPE", interval: 15, status: "no-fetcher", follow: "n/a", coverage: 0, age: null, fetcher: false },
  { id: "hyperliquid-btc-5m", venue: "hyperliquid", source: "Hyperliquid Info", instrument: "BTC", interval: 5, status: "retention-limited", follow: "n/a", coverage: 0.28, age: 86400, fetcher: false },
]

interface SimulatedJob {
  job: Job
  doneAt: number
  firstBucketCount: number
}

function exampleById(id: string) {
  const example = examples.find((feed) => feed.id === id)
  if (!example) throw new Error("Unknown demo feed")
  return example
}

function active(job: Job) {
  return job.state === "queued" || job.state === "running"
}

function simulatedHistory(example: Example, created: number): FeedDetail["history"] {
  if (!example.latency || example.age === null) return undefined
  const [p50, p95] = example.latency
  const age = example.age
  return Array.from({ length: 25 }, (_, index) => ({
    at_ms: created - (24 - index) * 60 * minute,
    ingest_latency_ms: index % 6 === 0 ? p95 : p50 + (index % 5) * 75,
    data_age_seconds: example.follow === "stalled"
      ? Math.max(example.interval * 60, age - (24 - index) * 300)
      : age + (index % 4) * 11,
  }))
}

export function createDemoFeeds(now: () => number) {
  const created = now()
  const initialPeriod = new Date(created).toISOString().slice(0, 7)
  const records: SimulatedJob[] = []
  let nextId = 1

  function bounds(period: string, interval: number) {
    if (/^\d{4}-(0[1-9]|1[0-2])$/.test(period)) {
      const month = new Date(`${period}-01T00:00:00Z`)
      const start = month.getTime() / minute
      month.setUTCMonth(month.getUTCMonth() + 1)
      return { start, total: (month.getTime() / minute - start) / interval }
    }
    const [from, to, extra] = period.split("..")
    const today = new Date(now()).toISOString().slice(0, 10)
    const { start, end } = dateRange(from, extra === undefined ? to : "", rangeStart, today)
    return { start: start / minute, total: (end - start) / minute / interval }
  }

  function enqueue(example: Example, period: string, delay: number, state: Job["state"], firstBucketCount: number) {
    const started = now()
    const job: Job = {
      id: nextId++,
      feed: example.id,
      period,
      state,
      buckets_done: firstBucketCount,
      buckets_total: bounds(period, example.interval).total,
      error: state === "failed" ? example.error ?? null : null,
      created_at: Math.floor(started / 1000),
      started_at: state === "queued" ? null : Math.floor(started / 1000),
      finished_at: state === "failed" || state === "done" ? Math.floor(started / 1000) : null,
    }
    records.unshift({ job, doneAt: started + delay, firstBucketCount })
    return { job_id: job.id }
  }

  for (const example of examples) {
    const total = bounds(initialPeriod, example.interval).total
    if (example.status === "complete") enqueue(example, initialPeriod, 0, "done", total)
    if (example.status === "failed") enqueue(example, initialPeriod, 0, "failed", Math.round(total * example.coverage))
    if (example.status === "syncing") enqueue(example, initialPeriod, 45_000, "running", Math.round(total * example.coverage))
  }

  function jobs(): Job[] {
    const ms = now()
    const seconds = Math.floor(ms / 1000)
    return records.map(({ job, doneAt, firstBucketCount }) => {
      if (active(job)) {
        const duration = doneAt - job.created_at * 1000
        if (ms >= doneAt) {
          job.state = "done"
          job.started_at ??= job.created_at
          job.finished_at = Math.floor(doneAt / 1000)
          job.buckets_done = job.buckets_total
        } else if (seconds > job.created_at) {
          job.state = "running"
          job.started_at ??= seconds
          job.buckets_done = firstBucketCount + Math.floor(
            (job.buckets_total - firstBucketCount) * (1 - (doneAt - ms) / duration),
          )
        }
      }
      return { ...job }
    })
  }

  function feedSummary(example: Example): FeedSummary {
    const age = example.age === null ? null : example.age + Math.floor((now() - created) / 1000)
    return {
      feed: {
        id: example.id, venue: example.venue, source: example.source, instrument: example.instrument,
        dataset: "candles", interval_minutes: example.interval, start: rangeStart,
        fetcher: example.fetcher ? "demo" : null, parent: null,
      },
      follow_state: example.follow,
      last_bucket_end: example.age === null ? null : created - example.age * 1000,
      data_age_seconds: age,
      lag_intervals: age === null ? null : Math.floor(age / (60 * example.interval)),
      ingest_latency_p50_ms: example.latency?.[0] ?? null,
      ingest_latency_p95_ms: example.latency?.[1] ?? null,
      source_rtt_ms: example.latency?.[2] ?? null,
      clock_skew: false,
    }
  }

  function summary(example: Example, period: string, history: Job[]): DatasetSummary {
    const expected = bounds(period, example.interval).total
    const relevant = history.filter((job) => job.feed === example.id && job.period === period)
    const latest = relevant[0]?.state
    const baseStatus = example.status === "syncing" || example.status === "failed" ? "partial" : example.status
    const covered = relevant.some((job) => job.state === "done") ? expected : Math.round(expected * example.coverage)
    const status = latest === "queued" || latest === "running" ? "syncing"
      : latest === "failed" ? "failed"
      : covered === expected ? "complete"
      : baseStatus
    return {
      ...feedSummary(example),
      dataset_id: example.id,
      period,
      status,
      sync_period_allowed: expected * example.interval <= 31 * 1440,
      live_eligible: false,
      covered_count: covered,
      expected_count: expected,
      covered_fraction: { numerator: covered, denominator: expected },
      error: status === "failed" ? example.error : undefined,
    }
  }

  function detail(id: string, period: string): DatasetDetail {
    const example = exampleById(id)
    const currentJobs = jobs()
    const feed = summary(example, period, currentJobs)
    const { start, total } = bounds(period, example.interval)
    const gapStart = start + (feed.covered_count ?? 0) * example.interval
    const end = start + total * example.interval
    return {
      ...feed,
      gapRanges: gapStart < end ? [{ start: gapStart, end }] : [],
      jobs: currentJobs.filter((job) => job.feed === id),
      history: simulatedHistory(example, created),
      quarantine_reasons: example.status === "failed" ? ["Example batch: duplicate bucket timestamp."] : [],
    }
  }

  return {
    async live() {
      return { feeds: examples.map(feedSummary), mock: false }
    },
    async liveDetail(id: string): Promise<FeedDetail> {
      const example = exampleById(id)
      const currentJobs = jobs()
      return {
        ...feedSummary(example),
        jobs: currentJobs.filter(job => job.feed === id),
        history: simulatedHistory(example, created),
      }
    },
    async list(period: string): Promise<FeedList> {
      const currentJobs = jobs()
      const today = new Date(now()).toISOString().slice(0, 10)
      return {
        datasets: examples.map(example => summary(example, period, currentJobs)),
        mock: false,
        rangeStart,
        rangeEnd: today,
        presets: [
          { label: "Last 30 days", from: new Date(now() - 29 * 1440 * minute).toISOString().slice(0, 10) },
          { label: "Year to date", from: `${today.slice(0, 4)}-01-01` },
          { label: "Since inception", from: rangeStart },
        ],
      }
    },
    async detail(id: string, period: string) {
      return detail(id, period)
    },
    async health() {
      const feeds = examples.flatMap((example): HealthEntry[] => {
        if (example.follow !== "stalled" && example.follow !== "lagging") return []
        return [{ id: example.id, follow_state: example.follow, data_age_seconds: feedSummary(example).data_age_seconds }]
      })
      return { feeds }
    },
    async jobs() {
      return { jobs: jobs(), mock: false, cancelDisabledReason: null, cancelRunning: false }
    },
    async sync(id: string, period: string) {
      const example = exampleById(id)
      if (!example.fetcher) throw new Error("Feed has no fetcher")
      const history = jobs()
      const ongoing = history.find((job) => job.feed === id && job.period === period && active(job))
      if (ongoing) return { job_id: ongoing.id }
      const coverage = summary(example, period, history)
      if (!coverage.sync_period_allowed) throw new Error("Sync ranges are limited to 31 UTC days")
      return enqueue(example, period, 10_000, "queued", coverage.covered_count ?? 0)
    },
    async cancel(id: number) {
      jobs()
      const job = records.find(({ job }) => job.id === id)?.job
      if (!job) throw new Error("Unknown job")
      if (job.state === "cancelled") return "cancelled" as const
      if (job.state !== "queued") throw new Error("Only queued jobs can be cancelled")
      job.state = "cancelled"
      job.finished_at = Math.floor(now() / 1000)
      return "cancelled" as const
    },
  }
}
