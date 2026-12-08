import { CartesianGrid, Line, LineChart, XAxis, YAxis } from "recharts"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { ChartContainer, ChartTooltip, ChartTooltipContent } from "@/components/ui/chart"
import { Separator } from "@/components/ui/separator"
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from "@/components/ui/sheet"
import { Skeleton } from "@/components/ui/skeleton"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { formatPeriod } from "@/lib/feed-period"
import type { FeedDetail as Detail } from "@/lib/feeds-api"
import { formatAge, formatCoverage, formatLatency, formatUtc } from "@/lib/feed-format"
import { StatusBadge } from "./dashboard-status"
import { JobTable } from "./jobs-page"

const chart = {
  ingest_latency_ms: { label: "Ingest (ms)", color: "var(--chart-1)" },
  data_age_seconds: { label: "Age (s)", color: "var(--chart-2)" },
}

function gapRanges(gaps: number[], interval: number) {
  const ranges: { start: number; end: number }[] = []
  for (const gap of gaps) {
    const previous = ranges.at(-1)
    if (previous?.end === gap) previous.end += interval
    else ranges.push({ start: gap, end: gap + interval })
  }
  return ranges
}

function GapList({ ranges }: { ranges: { start: number; end: number }[] }) {
  return ranges.length === 0 ? <p className="text-sm text-muted-foreground">No gaps in this period.</p> : (
    <ul className="max-h-64 overflow-auto divide-y rounded-lg border px-3 text-sm">
      {ranges.map(({ start, end }) => <li className="py-2" key={start}>{formatUtc(start * 60_000)} → {formatUtc(end * 60_000)}</li>)}
    </ul>
  )
}

export function FeedDetail({ id, detail, loading, error, close }: {
  id: string | null
  detail: Detail | null
  loading: boolean
  error: string | null
  close: () => void
}) {
  return (
    <Sheet open={id !== null} onOpenChange={open => { if (!open) close() }}>
      <SheetContent className="w-full overflow-y-auto sm:max-w-2xl">
        <SheetHeader>
          <SheetTitle>{detail ? `${detail.feed.instrument} · ${detail.feed.source}` : id}</SheetTitle>
          <SheetDescription>{detail ? `${detail.feed.dataset.replaceAll("_", " ")} · ${detail.feed.interval_minutes}m · ${formatPeriod(detail.period)} UTC` : "Feed detail"}</SheetDescription>
        </SheetHeader>
        <div className="grid gap-5 px-4 pb-6">
          {loading && <Skeleton className="h-52 w-full" />}
          {error && <p role="alert" className="text-red-300">{error}</p>}
          {detail && (
            <>
              <div className="flex flex-wrap gap-2"><StatusBadge state={detail.status} /><StatusBadge state={detail.follow_state} /></div>
              <dl className="grid grid-cols-2 gap-3 text-sm sm:grid-cols-3">
                <div><dt className="text-muted-foreground">Coverage</dt><dd>{formatCoverage(detail.covered_fraction)}</dd></div>
                <div><dt className="text-muted-foreground">Last data</dt><dd>{formatUtc(detail.last_bucket_end)}<br />{formatAge(detail.data_age_seconds)}</dd></div>
                <div><dt className="text-muted-foreground">Source round trip</dt><dd>{formatLatency(detail.source_rtt_ms)}</dd></div>
              </dl>
              {detail.clock_skew && <p className="text-sm text-amber-300">Clock skew detected in the source evidence.</p>}
              <Card>
                <CardHeader><CardTitle>Freshness and ingest latency · 24h</CardTitle></CardHeader>
                <CardContent>
                  {detail.history?.length ? (
                    <>
                      <p className="mb-2 text-xs text-muted-foreground">Dots mark ingest latency (ms) when the fetch ledger first records a newer bucket. The dashed line shows its age in seconds at each sample. Times are UTC.</p>
                      <ChartContainer config={chart} className="h-48 w-full">
                        <LineChart accessibilityLayer data={detail.history}>
                          <CartesianGrid vertical={false} />
                          <XAxis dataKey="at_ms" type="number" domain={["dataMin", "dataMax"]} tickFormatter={ms => new Date(ms).toISOString().slice(11, 16)} />
                          <YAxis yAxisId="latency" width={36} />
                          <YAxis yAxisId="age" orientation="right" width={36} />
                          <ChartTooltip content={<ChartTooltipContent labelFormatter={(_label, items) => formatUtc(items[0]?.payload?.at_ms)} />} />
                          <Line yAxisId="latency" dataKey="ingest_latency_ms" stroke="var(--color-ingest_latency_ms)" strokeWidth={0} dot={{ r: 3, fill: "var(--color-ingest_latency_ms)" }} isAnimationActive={false} />
                          <Line yAxisId="age" dataKey="data_age_seconds" stroke="var(--color-data_age_seconds)" strokeDasharray="5 4" dot={false} isAnimationActive={false} />
                        </LineChart>
                      </ChartContainer>
                    </>
                  ) : <p className="text-sm text-muted-foreground">No time series available for this feed.</p>}
                </CardContent>
              </Card>
              <Separator />
              <Tabs defaultValue="gaps">
                <TabsList><TabsTrigger value="gaps">Gaps</TabsTrigger><TabsTrigger value="jobs">Job history</TabsTrigger><TabsTrigger value="quarantine">Quarantine</TabsTrigger></TabsList>
                <TabsContent value="gaps" className="mt-2">
                  {detail.gapRanges || detail.buckets ? <GapList ranges={detail.gapRanges ?? gapRanges(detail.buckets?.gaps ?? [], detail.feed.interval_minutes)} /> : <p className="text-sm text-muted-foreground">{detail.error ?? "Gap data unavailable."}</p>}
                </TabsContent>
                <TabsContent value="jobs" className="mt-2"><JobTable jobs={detail.jobs} /></TabsContent>
                <TabsContent value="quarantine" className="mt-2">
                  {detail.quarantine_reasons?.length ? <ul className="list-disc space-y-2 pl-5 text-sm">{detail.quarantine_reasons.map(reason => <li key={reason}>{reason}</li>)}</ul> : <p className="text-sm text-muted-foreground">No quarantine reasons reported.</p>}
                </TabsContent>
              </Tabs>
            </>
          )}
        </div>
      </SheetContent>
    </Sheet>
  )
}
