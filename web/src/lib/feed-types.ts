export type FeedStatus = "complete" | "partial" | "empty" | "syncing" | "failed" | "no-fetcher"
export type FollowState = "live" | "lagging" | "stalled" | "not following" | "n/a"
export type JobState = "queued" | "running" | "done" | "failed" | "cancelled"

export interface Job {
  id: number
  feed: string
  period: string
  state: JobState
  buckets_done: number
  buckets_total: number
  error?: string | null
}

export interface Feed {
  feed: {
    id: string
    venue: string
    source: string
    instrument: string
    dataset: string
    interval_minutes: number
    fetcher?: string | null
  }
  status: FeedStatus
  covered_count?: number | null
  expected_count?: number | null
  follow_state?: FollowState | null
  last_bucket_end?: number | null
  data_age_seconds?: number | null
  ingest_latency_p50_ms?: number | null
  ingest_latency_p95_ms?: number | null
  source_rtt_ms?: number | null
  lag_intervals?: number | null
  clock_skew?: boolean
  retention_limited?: boolean
  stale?: boolean
  error?: string | null
  no_fetcher_reason?: string
}

export interface HealthEntry {
  id: string
  follow_state: "lagging" | "stalled"
  data_age_seconds?: number | null
}

export interface Dashboard {
  feeds: Feed[]
  jobs: Job[]
  stalled: HealthEntry[]
  period: string
  notice: "DEMO DATA" | null
  calendarOnly: boolean
  canCancel: boolean
}

export interface FreshnessSample {
  time_ms: number
  ingest_latency_ms: number | null
  data_age_seconds: number | null
}

export interface FeedDetail extends Feed {
  jobs: Job[]
  buckets?: { gaps: number[] }
  quarantine?: string[]
  freshness_history?: FreshnessSample[]
}

export function jobActive(job: Job) {
  return job.state === "queued" || job.state === "running"
}
