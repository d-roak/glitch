import { useState } from "react"
import { ArrowUpRight, RefreshCw } from "lucide-react"
import type { LegacyColumnDef as ColumnDef } from "@tanstack/react-table/legacy"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { FeedPeriodPicker } from "./feed-period-picker"
import { formatPeriod } from "@/lib/feed-period"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import { DashboardTable } from "./dashboard-table"
import { Meter, StatusBadge } from "./dashboard-status"
import type { FeedList, FeedSummary, Job } from "@/lib/feeds-api"
import { coveragePercent, formatAge, formatCoverage, formatLatency, formatUtc, isActiveJob, statusLabel } from "@/lib/feed-format"

export function FeedTable({ feeds, jobs, pending, open, sync }: {
  feeds: FeedSummary[]
  jobs: Job[]
  pending: string | null
  open: (id: string) => void
  sync: (id: string) => void
}) {
  const columns: ColumnDef<FeedSummary>[] = [
    { id: "feed", header: "Feed", cell: ({ row: { original: { feed } } }) => (
      <>
        <Button variant="link" className="h-auto p-0 font-semibold" onClick={() => open(feed.id)}>
          {feed.instrument} <ArrowUpRight aria-hidden="true" />
        </Button>
        <div className="text-xs text-muted-foreground capitalize">{feed.dataset.replaceAll("_", " ")} · {feed.interval_minutes}m</div>
      </>
    ) },
    { id: "source", header: "Source", cell: ({ row: { original: { feed } } }) => (
      <><div className="max-w-28 whitespace-normal text-xs font-medium">{feed.source}</div><div className="text-xs text-muted-foreground">{feed.venue}</div></>
    ) },
    { id: "period", header: "Period", cell: ({ row }) => formatPeriod(row.original.period) },
    { id: "coverage", header: "Coverage", cell: ({ row: { original: feed } }) => (
      <Meter label={`Coverage for ${feed.feed.id}`} value={coveragePercent(feed.covered_fraction)}
        caption={formatCoverage(feed.covered_fraction)} />
    ) },
    { id: "status", header: "Status", cell: ({ row: { original: feed } }) => {
      const job = jobs.find(job => job.feed === feed.feed.id && job.period === feed.period && isActiveJob(job))
      const percent = job?.buckets_total ? Math.round(100 * job.buckets_done / job.buckets_total) : null
      return <div className="flex flex-col items-start gap-1">
        <StatusBadge state={feed.status}>{feed.status === "syncing" && percent !== null ? `Syncing ${percent}%` : undefined}</StatusBadge>
        {feed.error && <div className="max-w-32 whitespace-normal text-xs text-red-300">{feed.error}</div>}
      </div>
    } },
    { id: "live", header: "Live", cell: ({ row: { original: feed } }) => (
      <div className="flex flex-col items-start gap-1">
        <StatusBadge state={feed.follow_state} />
        {feed.follow_state === "stalled" && <StatusBadge state="stale" />}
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
    { id: "sync", header: "Action", cell: ({ row: { original: { feed, status, enabled, sync_period_allowed } } }) => {
      const reason = enabled === false ? "Feed is disabled" : !feed.fetcher ? "No fetcher configured" : status === "syncing" ? "Sync already in progress" : sync_period_allowed === false ? "Sync ranges are limited to 31 UTC days" : null
      const button = (
        <Button type="button" size="sm" variant="outline" aria-label={`Sync ${feed.id}`}
          disabled={reason !== null || pending !== null} onClick={() => sync(feed.id)}>
          <RefreshCw aria-hidden="true" /> {pending === feed.id ? "Queuing…" : "Sync"}
        </Button>
      )
      return reason ? (
        <Tooltip>
          <TooltipTrigger asChild><span tabIndex={0} aria-label={reason}>{button}</span></TooltipTrigger>
          <TooltipContent>{reason}</TooltipContent>
        </Tooltip>
      ) : button
    } },
  ]
  return <DashboardTable data={feeds} columns={columns} empty="No feeds match these filters." openRow={row => open(row.feed.id)} />
}

const filters = [
  { label: "Venue", values: (feed: FeedSummary) => [feed.feed.venue] },
  { label: "Instrument", values: (feed: FeedSummary) => [feed.feed.instrument] },
  { label: "Interval", values: (feed: FeedSummary) => [`${feed.feed.interval_minutes}m`] },
  { label: "Status", values: (feed: FeedSummary) => feed.follow_state === "stalled" ? [feed.status, "stale"] : [feed.status] },
]

export function FeedsPage({ period, rangeStart, rangeEnd, presets, setPeriod, addFeed, ...table }: React.ComponentProps<typeof FeedTable> & Pick<FeedList, "rangeStart" | "rangeEnd" | "presets"> & {
  period: string
  setPeriod: (period: string) => void
  addFeed?: React.ReactNode
}) {
  const [selected, setSelected] = useState<Record<string, string>>({})
  const filtered = table.feeds.filter(feed => filters.every(({ label, values }) => !selected[label] || values(feed).includes(selected[label])))
  return (
    <Card>
      <CardHeader>
        <div className="flex items-center justify-between gap-3">
          <CardTitle className="text-lg">Feed coverage</CardTitle>
          <div className="flex items-center gap-3"><span className="text-xs text-muted-foreground">{filtered.length} of {table.feeds.length} feeds</span>{addFeed}</div>
        </div>
        <FeedPeriodPicker period={period} rangeStart={rangeStart} rangeEnd={rangeEnd} presets={presets} setPeriod={setPeriod} />
        <div className="mt-3 flex flex-wrap items-end gap-3">
          {filters.map(({ label, values }) => {
            const options = [...new Set(table.feeds.flatMap(values))].sort()
            if (selected[label] && !options.includes(selected[label])) options.push(selected[label])
            return (
              <div key={label} className="grid gap-1.5 text-xs text-muted-foreground">
                <label htmlFor={`filter-${label}`}>{label}</label>
                <Select value={selected[label] || "__all"} onValueChange={value => setSelected({ ...selected, [label]: value === "__all" ? "" : value })}>
                  <SelectTrigger id={`filter-${label}`} className="min-w-30 text-foreground"><SelectValue /></SelectTrigger>
                  <SelectContent>
                    <SelectItem value="__all">All</SelectItem>
                    {options.map(value => <SelectItem key={value} value={value}>{label === "Status" ? statusLabel(value) : value}</SelectItem>)}
                  </SelectContent>
                </Select>
              </div>
            )
          })}
        </div>
      </CardHeader>
      <CardContent className="px-2 sm:px-5">
        <div className="overflow-hidden rounded-lg border"><FeedTable {...table} feeds={filtered} /></div>
      </CardContent>
    </Card>
  )
}
