import { renderToStaticMarkup } from "react-dom/server"
import { TooltipProvider } from "../src/components/ui/tooltip"
import { FeedsPage } from "../src/feeds-page"
import { ArchiveTable } from "../src/archive-page"
import { createFeedsClient, type DatasetSummary, type Job } from "../src/lib/feeds-api"

export async function renderFeedTableFixture() {
  const cases: [DatasetSummary["status"], DatasetSummary["follow_state"]][] = [
    ["complete", "live"], ["partial", "lagging"], ["syncing", "not following"],
    ["empty", "not following"], ["failed", "stalled"], ["no-fetcher", "n/a"],
    ["retention-limited", "n/a"], ["stale", "not following"],
  ]
  const rows: DatasetSummary[] = cases.map(([status, follow_state], index) => ({
    feed: {
      id: `test-${index}`, source: "fixture", venue: index === 0 ? "<img src=x onerror=alert(1)>" : "coinbase",
      instrument: "BTC-USD", dataset: "candles", interval_minutes: 60, start: "2026-01-01",
      fetcher: status === "no-fetcher" ? null : "coinbase_candles", parent: null,
    },
    dataset_id: `test-${index}`, period: "2026-12", status, follow_state, live_eligible: false,
    last_bucket_end: null, data_age_seconds: null, lag_intervals: null,
    ingest_latency_p50_ms: null, ingest_latency_p95_ms: null, source_rtt_ms: null,
    clock_skew: false, enabled: status !== "stale",
  }))
  const jobs: Job[] = [{
    id: 1, feed: "test-2", period: "2026-12", state: "running",
    buckets_done: 8, buckets_total: 10, error: null,
    created_at: 0, started_at: 0, finished_at: null,
  }]
  const api = createFeedsClient(async path => Response.json(
    path === "/api/feeds" ? { feeds: rows } : { datasets: rows },
  ))
  const [{ feeds }, { datasets }] = await Promise.all([api.live(), api.list("2026-12")])
  return {
    live: renderToStaticMarkup(
      <TooltipProvider><FeedsPage mock={false} feeds={feeds} open={() => {}} addFeed={null} /></TooltipProvider>,
    ),
    mock: renderToStaticMarkup(
      <TooltipProvider><FeedsPage mock feeds={feeds} open={() => {}} addFeed={null} /></TooltipProvider>,
    ),
    archive: renderToStaticMarkup(
      <TooltipProvider><ArchiveTable feeds={datasets} jobs={jobs} pending={null} open={() => {}} sync={() => {}} /></TooltipProvider>,
    ),
  }
}
