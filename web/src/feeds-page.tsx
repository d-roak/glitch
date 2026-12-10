import { ArrowUpRight } from "lucide-react"
import type { LegacyColumnDef as ColumnDef } from "@tanstack/react-table/legacy"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import type { FeedSummary } from "@/lib/feeds-api"
import { formatAge, formatLatency, formatUtc, statusLabel } from "@/lib/feed-format"
import { useFeedFilters } from "./feed-filters"
import { DashboardTable } from "./dashboard-table"
import { StatusBadge } from "./dashboard-status"

function liveStatus(feed: FeedSummary) {
  return feed.enabled === false ? "disabled" : feed.follow_state
}

export function FeedsPage({ feeds, open, addFeed, mock }: {
  mock: boolean
  feeds: FeedSummary[]
  open: (id: string) => void
  addFeed: React.ReactNode
}) {
  const { filtered, controls } = useFeedFilters(feeds, {
    label: "Live status",
    value: liveStatus,
    format: statusLabel,
  })
  const columns: ColumnDef<FeedSummary>[] = [
    { id: "feed", header: "Feed", cell: ({ row: { original: { feed } } }) => (
      <>
        <Button variant="link" className="h-auto p-0 font-semibold" onClick={() => open(feed.id)}>
          {feed.instrument} <ArrowUpRight aria-hidden="true" />
        </Button>
        <div className="text-xs text-muted-foreground">{feed.venue} · {feed.interval_minutes}m{feed.class === "rwa" && " · RWA"}</div>
      </>
    ) },
    { id: "live", header: "Live", cell: ({ row: { original: feed } }) => (
      <div className="flex flex-col items-start gap-1">
        <StatusBadge state={liveStatus(feed)} />
        {liveStatus(feed) === "stalled" && <StatusBadge state="stale" />}
      </div>
    ) },
    { id: "last", header: "Last data", cell: ({ row: { original: feed } }) => (
      <>
        <div className="text-xs">{formatUtc(feed.last_bucket_end).split(/ (?=\d{2}:)/).map(part => <div key={part}>{part}</div>)}</div>
        {feed.data_age_seconds !== null && <div className="text-xs text-muted-foreground">{formatAge(feed.data_age_seconds)}</div>}
        {feed.clock_skew && <span className="text-xs text-amber-300">Clock skew detected</span>}
      </>
    ) },
    { id: "latency", header: "Latency", cell: ({ row: { original: feed } }) => (
      <>
        <div className="text-xs tabular-nums">{feed.ingest_latency_p50_ms === null && feed.ingest_latency_p95_ms === null ? "Unavailable" : `${formatLatency(feed.ingest_latency_p50_ms)} / ${formatLatency(feed.ingest_latency_p95_ms)}`}</div>
        <div className="text-xs text-muted-foreground">p50 / p95</div>
      </>
    ) },
  ]
  return (
    <Card>
      <CardHeader>
        <div className="flex items-center justify-between gap-3">
          <CardTitle className="text-lg">Feeds</CardTitle>
          <div className="flex items-center gap-3">
            <span className="text-xs text-muted-foreground">Showing {filtered.length} of {feeds.length} feeds</span>
            {addFeed}
          </div>
        </div>
        {controls}
      </CardHeader>
      <CardContent className="px-2 sm:px-5">
        {!mock && <p className="mb-3 text-sm text-muted-foreground">
          Binance WebSocket collection is disabled. To use it when available, the operator must first review and record acceptance of the{" "}
          <a className="underline underline-offset-2" href="https://www.binance.com/en/about-legal/terms" target="_blank" rel="noreferrer">Binance Terms of Use</a>.
        </p>}
        <div className="overflow-hidden rounded-lg border">
          <DashboardTable data={filtered} columns={columns} empty="No feeds match these filters." openRow={row => open(row.feed.id)} />
        </div>
      </CardContent>
    </Card>
  )
}
