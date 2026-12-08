import { useState } from "react"
import { AlertCircleIcon, ArrowDownToLineIcon, CalendarDaysIcon, FilterIcon } from "lucide-react"
import type { ColumnDef } from "@tanstack/react-table"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { Progress } from "@/components/ui/progress"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import { StateBadge } from "@/components/feed-badges"
import { DataTable } from "@/components/data-table"
import { coverageLabels, coveragePercent, currentMonth, formatAge, formatLatency, formatPeriod, formatUtc } from "@/lib/feed-format"
import type { CoveragePeriod } from "@/lib/feed-format"
import { jobActive } from "@/lib/feed-types"
import type { Dashboard, Feed } from "@/lib/feed-types"

type Option = { value: string; label: string }

function SelectField({ label, value, options, onChange }: {
  label: string; value: string; options: Option[]; onChange: (value: string) => void
}) {
  return (
    <label className="flex flex-col gap-1.5 text-xs font-medium text-muted-foreground">
      {label}
      <Select value={value} onValueChange={onChange}>
        <SelectTrigger aria-label={label} className="w-full min-w-24 text-foreground">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {options.map((option) => <SelectItem key={option.value} value={option.value}>{option.label}</SelectItem>)}
        </SelectContent>
      </Select>
    </label>
  )
}

function PeriodPicker({ snapshot, onPeriod }: {
  snapshot: Dashboard; onPeriod: (period: CoveragePeriod) => void
}) {
  const [kind, setKind] = useState(snapshot.calendarOnly ? "month" : "30d")
  const [month, setMonth] = useState(snapshot.calendarOnly ? snapshot.period : currentMonth())
  const [from, setFrom] = useState("")
  const [to, setTo] = useState("")
  const presets = [
    { value: "30d", label: "Last 30 days" }, { value: "ytd", label: "Year to date" },
    { value: "all", label: "Since inception" }, { value: "from-to", label: "Custom dates" },
    { value: "month", label: "Calendar month" },
  ]
  return (
    <form className="flex flex-wrap items-end gap-3" onSubmit={(event) => {
      event.preventDefault()
      if (kind === "month") onPeriod({ kind, value: month })
      else if (kind === "from-to" && from <= to) onPeriod({ kind, from, to })
      else if (kind === "30d" || kind === "ytd" || kind === "all") onPeriod({ kind })
    }}>
      {!snapshot.calendarOnly && (
        <SelectField label="Period preset" value={kind} options={presets} onChange={(value) => {
          setKind(value)
          if (value === "30d" || value === "ytd" || value === "all") onPeriod({ kind: value })
        }} />
      )}
      {kind === "month" && (
        <label className="flex flex-col gap-1.5 text-xs text-muted-foreground">
          Calendar month (UTC)
          <Input type="month" value={month} onChange={(event) => setMonth(event.target.value)} required />
        </label>
      )}
      {kind === "from-to" && (
        <>
          <label className="flex flex-col gap-1.5 text-xs text-muted-foreground">
            From (UTC)
            <Input type="date" value={from} max={to || undefined} onChange={(event) => setFrom(event.target.value)} required />
          </label>
          <label className="flex flex-col gap-1.5 text-xs text-muted-foreground">
            To (UTC)
            <Input type="date" value={to} min={from || undefined} onChange={(event) => setTo(event.target.value)} required />
          </label>
        </>
      )}
      {(kind === "month" || kind === "from-to") && <Button type="submit" variant="outline">Apply period</Button>}
    </form>
  )
}

function Coverage({ feed }: { feed: Feed }) {
  const percent = coveragePercent(feed.covered_count, feed.expected_count)
  if (percent == null) {
    return <span className="text-muted-foreground">{feed.expected_count === 0 ? "No expected buckets" : "Unavailable"}</span>
  }
  return (
    <div className="grid min-w-20 gap-1.5">
      <span className="tabular-nums">{percent}%</span>
      <Progress value={percent} aria-label="Archive coverage" />
    </div>
  )
}

function SyncButton({ feed, busy, onSync }: { feed: Feed; busy: boolean; onSync: (id: string) => void }) {
  const reason = !feed.feed.fetcher || feed.status === "no-fetcher"
    ? feed.no_fetcher_reason ?? "No fetcher is registered for this feed."
    : null
  if (reason) {
    return (
      <Tooltip>
        <TooltipTrigger asChild>
          <span tabIndex={0} aria-label={reason}>
            <Button size="sm" variant="outline" disabled>Sync</Button>
          </span>
        </TooltipTrigger>
        <TooltipContent>{reason}</TooltipContent>
      </Tooltip>
    )
  }
  return (
    <Button size="sm" variant="outline" disabled={busy} onClick={() => onSync(feed.feed.id)}
      aria-label={`Sync ${feed.feed.instrument} ${feed.feed.dataset}`}>
      <ArrowDownToLineIcon data-icon="inline-start" /> Sync
    </Button>
  )
}

const fieldOptions = (values: Array<string | number>) => [
  { value: "any", label: "All" },
  ...[...new Set(values.map(String))].sort().map((value) => ({ value, label: value })),
]

const intervalLabel = (minutes: number) => minutes % 60 === 0 ? `${minutes / 60}h` : `${minutes}m`

export function FeedsPage({ snapshot, onPeriod, onSync, syncing }: {
  snapshot: Dashboard
  onPeriod: (period: CoveragePeriod) => void
  onSync: (id: string) => void
  syncing: string | null
}) {
  const [venue, setVenue] = useState("any")
  const [instrument, setInstrument] = useState("any")
  const [interval, setInterval] = useState("any")
  const [status, setStatus] = useState("any")
  const rows = snapshot.feeds.filter((row) =>
    (venue === "any" || row.feed.venue === venue) &&
    (instrument === "any" || row.feed.instrument === instrument) &&
    (interval === "any" || intervalLabel(row.feed.interval_minutes) === interval) &&
    (status === "any" || row.status === status || (status === "stale" && row.stale) ||
      (status === "retention-limited" && row.retention_limited)))
  const columns: ColumnDef<Record<never, never>, Feed>[] = [
    { id: "dataset", header: "Dataset", cell: ({ row: { original } }) => (
      <div className="min-w-24">
        <span className="font-medium">{original.feed.dataset}</span>
        <div className="text-xs text-muted-foreground">{intervalLabel(original.feed.interval_minutes)}</div>
      </div>
    ) },
    { id: "source", header: "Source", cell: ({ row: { original } }) => (
      <div className="min-w-24">{original.feed.source}<div className="text-xs text-muted-foreground">{original.feed.venue}</div></div>
    ) },
    { id: "instrument", header: "Instrument", cell: ({ row }) => row.original.feed.instrument },
    { id: "period", header: "Period", cell: () => formatPeriod(snapshot.period) },
    { id: "coverage", header: "Coverage", cell: ({ row }) => <Coverage feed={row.original} /> },
    { id: "status", header: "Status", cell: ({ row: { original } }) => {
      const job = snapshot.jobs.find((entry) => entry.feed === original.feed.id && jobActive(entry) &&
        (entry.period === snapshot.period || !snapshot.calendarOnly))
      const percent = coveragePercent(job?.buckets_done, job?.buckets_total)
      const tone = original.status === "complete" ? "healthy" : original.status === "failed" ? "problem" :
        original.status === "syncing" || original.status === "partial" ? "attention" : "neutral"
      return (
        <div className="flex flex-col items-start gap-1">
          <StateBadge tone={tone}>
            {original.status === "syncing" && percent !== null ? `syncing ${percent}%` : coverageLabels[original.status]}
          </StateBadge>
          {original.stale && <StateBadge tone="attention">STALE</StateBadge>}
          {original.retention_limited && <StateBadge tone="attention">retention-limited</StateBadge>}
          {original.error && <p className="max-w-40 whitespace-normal text-xs text-muted-foreground">{original.error}</p>}
        </div>
      )
    } },
    { id: "live", header: "Live", cell: ({ row: { original } }) => (
      <StateBadge tone={original.clock_skew || original.follow_state === "lagging" ? "attention" :
        original.follow_state === "live" ? "healthy" : original.follow_state === "stalled" ? "problem" : "neutral"}>
        {original.clock_skew ? "clock skew" : original.follow_state ?? "unknown"}
      </StateBadge>
    ) },
    { id: "last", header: "Last data", cell: ({ row: { original } }) => (
      <div className="tabular-nums">
        {formatUtc(original.last_bucket_end)}
        {original.clock_skew
          ? <div className="max-w-36 whitespace-normal text-xs text-muted-foreground">Timestamp ahead of service clock</div>
          : original.data_age_seconds != null && <div className="text-xs text-muted-foreground">{formatAge(original.data_age_seconds)} ago</div>}
      </div>
    ) },
    { id: "latency", header: "Latency p50 / p95", cell: ({ row: { original } }) => (
      <span className="tabular-nums">{original.clock_skew ? "—" :
        `${formatLatency(original.ingest_latency_p50_ms)} / ${formatLatency(original.ingest_latency_p95_ms)}`}</span>
    ) },
    { id: "sync", header: "Sync", cell: ({ row }) => <SyncButton feed={row.original} busy={syncing !== null} onSync={onSync} /> },
  ]

  return (
    <div className="grid gap-5">
      {snapshot.stalled.length > 0 && (
        <Alert className="bg-card">
          <AlertCircleIcon aria-hidden="true" />
          <AlertTitle><StateBadge tone="problem">Stalled feeds</StateBadge></AlertTitle>
          <AlertDescription>
            {snapshot.stalled.map((entry) => (
              <p key={entry.id}>{snapshot.feeds.find((row) => row.feed.id === entry.id)?.feed.instrument ?? entry.id}
                {entry.data_age_seconds != null && ` · last data ${formatAge(entry.data_age_seconds)} ago`}</p>
            ))}
          </AlertDescription>
        </Alert>
      )}
      <Card size="sm">
        <CardHeader>
          <CardTitle className="flex items-center gap-2"><CalendarDaysIcon className="size-4" /> Coverage period</CardTitle>
        </CardHeader>
        <CardContent>
          <PeriodPicker key={String(snapshot.calendarOnly)} snapshot={snapshot} onPeriod={onPeriod} />
        </CardContent>
      </Card>
      <Card className="gap-0 pt-0 pb-0">
        <CardHeader className="border-b pt-4">
          <CardTitle className="flex items-center gap-2"><FilterIcon className="size-4" /> Filters</CardTitle>
          <div className="flex flex-wrap gap-3 pt-2">
            <SelectField label="Venue" value={venue} options={fieldOptions(snapshot.feeds.map((row) => row.feed.venue))} onChange={setVenue} />
            <SelectField label="Instrument" value={instrument} options={fieldOptions(snapshot.feeds.map((row) => row.feed.instrument))} onChange={setInstrument} />
            <SelectField label="Interval" value={interval} options={fieldOptions(snapshot.feeds.map((row) => intervalLabel(row.feed.interval_minutes)))} onChange={setInterval} />
            <SelectField label="Status" value={status} options={[
              { value: "any", label: "All" },
              ...Object.entries(coverageLabels).map(([value, label]) => ({ value, label })),
              { value: "stale", label: "Stale" }, { value: "retention-limited", label: "Retention-limited" },
            ]} onChange={setStatus} />
          </div>
        </CardHeader>
        <DataTable columns={columns} rows={rows} rowKey={(row) => row.feed.id} empty="No feeds match these filters." />
        <p className="border-t px-4 py-2.5 text-xs text-muted-foreground">{rows.length} of {snapshot.feeds.length} feeds · {formatPeriod(snapshot.period)}</p>
      </Card>
    </div>
  )
}
