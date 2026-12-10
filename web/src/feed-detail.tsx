import { Input } from "@/components/ui/input"
import { useState } from "react"
import { Button } from "@/components/ui/button"
import { CartesianGrid, Line, LineChart, XAxis, YAxis } from "recharts"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { ChartContainer, ChartTooltip, ChartTooltipContent } from "@/components/ui/chart"
import { Separator } from "@/components/ui/separator"
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from "@/components/ui/sheet"
import { Skeleton } from "@/components/ui/skeleton"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { formatPeriod } from "@/lib/feed-period"
import { readRestSettings, type CreateFeed, type DatasetDetail, type FeedDetail as Detail, type RestSettings, type SourceEdit } from "@/lib/feeds-api"
import { formatAge, formatCoverage, formatLatency, formatUtc } from "@/lib/feed-format"
import { formatHistoryTick, freshnessPlot } from "@/lib/feed-history"
import { StatusBadge } from "./dashboard-status"
import { JobTable } from "./jobs-page"
import { RestSettingsFields } from "./rest-settings-fields"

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

function FeedControls({ enabled, endpoint, authRef, restSettings, canEditEndpoint, testSource, setSource, setEnabled, remove }: {
  enabled: boolean
  endpoint?: string
  authRef?: string
  restSettings?: RestSettings
  canEditEndpoint: boolean
  testSource?: (source: SourceEdit) => Promise<Record<string, unknown>[]>
  setSource: (source: SourceEdit) => Promise<void>
  setEnabled: (enabled: boolean) => Promise<void>
  remove: () => Promise<void>
}) {
  const [sample, setSample] = useState<Record<string, unknown>[] | null>(null)
  const [confirm, setConfirm] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState("")
  async function run(action: () => Promise<void>) {
    setBusy(true)
    setError("")
    try {
      await action()
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure))
    } finally {
      setBusy(false)
    }
  }
  return <div className="grid gap-2">
    {endpoint && (canEditEndpoint ? <form className="flex flex-wrap items-end gap-2" onChange={() => setSample(null)} onSubmit={event => {
      event.preventDefault()
      const fields = new FormData(event.currentTarget)
      const source = {
        endpoint: String(fields.get("endpoint")),
        auth_ref: String(fields.get("auth_ref")) || undefined,
        rest_settings: restSettings && readRestSettings(fields),
      }
      setSample(null)
      if (testSource && (event.nativeEvent as SubmitEvent).submitter?.getAttribute("value") === "test") {
        void run(async () => setSample(await testSource(source)))
      } else {
        void run(() => setSource(source))
      }
    }}>
      <label className="grid min-w-0 flex-1 gap-1.5 text-sm">HTTPS endpoint
        <Input name="endpoint" key={endpoint} defaultValue={endpoint} type="url" required disabled={busy} />
      </label>
      <label className="grid gap-1.5 text-sm">Auth reference (optional)
        <Input name="auth_ref" key={authRef ?? ""} defaultValue={authRef} placeholder="GLITCH_FEED_AUTH" pattern="GLITCH_[A-Z][A-Z0-9_]{0,56}" maxLength={64} disabled={busy} />
      </label>
      {restSettings && <div className="w-full"><RestSettingsFields key={JSON.stringify(restSettings)} defaults={{ ...restSettings }} disabled={busy} /></div>}
      <Button size="sm" type="submit" variant="outline" disabled={busy}>Save source</Button>
      {testSource && <Button size="sm" type="submit" value="test" variant="outline" disabled={busy}>Test endpoint</Button>}
      {sample && <section aria-label="Parsed mock sample" className="w-full min-w-0">
        <p role="status" className="text-sm">Parsed mock sample</p>
        <pre className="max-h-32 overflow-auto rounded-md border p-2 text-xs">{JSON.stringify(sample, null, 2)}</pre>
      </section>}
    </form> : <div className="break-all text-sm text-muted-foreground">
      <p>HTTPS endpoint · {endpoint}</p>
      {authRef && <p>Auth reference · {authRef}</p>}
      <p>Source changes require a new feed ID once a sync has been queued.</p>
    </div>)}
    {confirm && <p className="text-sm">Remove this feed from the dashboard? Its archive and job history are kept.</p>}
    <div className="flex flex-wrap gap-2">
      {confirm ? <>
        <Button size="sm" variant="destructive" disabled={busy} onClick={() => void run(remove)}>Confirm remove</Button>
        <Button size="sm" variant="outline" disabled={busy} onClick={() => setConfirm(false)}>Cancel</Button>
      </> : <>
        <Button size="sm" variant="outline" disabled={busy} onClick={() => void run(() => setEnabled(!enabled))}>{enabled ? "Disable feed" : "Enable feed"}</Button>
        <Button size="sm" variant="outline" disabled={busy} onClick={() => setConfirm(true)}>Remove feed</Button>
      </>}
    </div>
    {error && <p role="alert" className="text-sm text-danger-text">{error}</p>}
  </div>
}

function DatasetControls({ label, save, remove }: {
  label: string | null | undefined
  save: (label: string) => Promise<void>
  remove: () => Promise<void>
}) {
  const [confirm, setConfirm] = useState(false)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState("")
  async function run(action: () => Promise<void>) {
    setBusy(true)
    setError("")
    try {
      await action()
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure))
    } finally {
      setBusy(false)
    }
  }

  return <div className="grid gap-3">
    <form className="flex items-end gap-2" onSubmit={event => {
      event.preventDefault()
      const value = new FormData(event.currentTarget).get("label")
      if (typeof value === "string") void run(() => save(value))
    }}>
      <label className="grid min-w-0 flex-1 gap-1.5 text-sm">Dataset label
        <Input name="label" key={label} defaultValue={label ?? ""} maxLength={80} required disabled={busy} />
      </label>
      <Button size="sm" type="submit" variant="outline" disabled={busy}>Save label</Button>
    </form>
    {confirm && <p className="text-sm">Remove this dataset from Archive and the backtest picker? Stored data and job history are kept.</p>}
    <div className="flex flex-wrap gap-2">
      {confirm ? <>
        <Button size="sm" variant="destructive" disabled={busy} onClick={() => void run(remove)}>Confirm remove</Button>
        <Button size="sm" variant="outline" disabled={busy} onClick={() => setConfirm(false)}>Cancel</Button>
      </> : <Button size="sm" variant="outline" disabled={busy} onClick={() => setConfirm(true)}>Remove from catalog</Button>}
    </div>
    {error && <p role="alert" className="text-sm text-danger-text">{error}</p>}
  </div>
}

export function FeedDetail({ id, detail, loading, error, close, openArchive, setFollowing, testEndpoint, setSource, setEnabled, remove, labelDataset, removeDataset }: {
  id: string | null
  detail: Detail | DatasetDetail | null
  loading: boolean
  error: string | null
  labelDataset: (label: string) => Promise<void>
  removeDataset: () => Promise<void>
  close: () => void
  openArchive: (id: string) => void
  setFollowing: (following: boolean) => Promise<void>
  testEndpoint: (input: CreateFeed) => Promise<Record<string, unknown>[]>
  setSource: (source: SourceEdit) => Promise<void>
  setEnabled: (enabled: boolean) => Promise<void>
  remove: () => Promise<void>
}) {
  const [followingPending, setFollowingPending] = useState(false)
  const [followError, setFollowError] = useState<string | null>(null)
  async function changeFollowing(following: boolean) {
    setFollowingPending(true)
    setFollowError(null)
    try {
      await setFollowing(following)
    } catch (failure) {
      setFollowError(failure instanceof Error ? failure.message : String(failure))
    } finally {
      setFollowingPending(false)
    }
  }
  const archive = detail && "dataset_id" in detail ? detail : null
  return (
    <Sheet open={id !== null} onOpenChange={open => { if (!open) close() }}>
      <SheetContent className="w-full overflow-y-auto sm:max-w-2xl">
        <SheetHeader>
          {detail?.mock === true && <p className="text-sm font-semibold">MOCK DATA · Provider responses are generated offline.</p>}
          <SheetTitle>{detail ? `${detail.feed.instrument} · ${detail.feed.source}` : id}</SheetTitle>
          <SheetDescription>{detail ? `${detail.feed.dataset.replaceAll("_", " ")} · ${detail.feed.interval_minutes}m${archive ? ` · ${formatPeriod(archive.period)} UTC` : ""}` : "Feed detail"}</SheetDescription>
        </SheetHeader>
        <div className="grid grid-cols-1 gap-5 px-4 pb-6">
          {loading && <Skeleton className="h-52 w-full" />}
          {error && <p role="alert" className="text-danger-text">{error}</p>}
          {detail && (
            <>
              <div className="flex flex-wrap gap-2">{archive ? <StatusBadge state={archive.status} /> : detail.enabled === false ? "Disabled" : <StatusBadge state={detail.follow_state} />}</div>
              {!archive && (detail.archive_visible === false
                ? <p className="text-sm text-muted-foreground">This feed is hidden from the Archive catalog.</p>
                : <Button className="w-fit" size="sm" variant="outline" onClick={() => openArchive(detail.feed.id)}>View archive coverage</Button>)}
              {!archive && detail.following !== undefined && <>
                <Button className="w-fit" size="sm" variant="outline" disabled={followingPending}
                  onClick={() => void changeFollowing(!detail.following)}>
                  {detail.following ? "Stop following" : "Start following"}
                </Button>
                {followError && <p role="alert" className="text-sm text-danger-text">{followError}</p>}
              </>}
              {!archive && detail.builtin === false && <FeedControls key={detail.feed.id} enabled={detail.enabled !== false} endpoint={detail.feed.endpoint} authRef={detail.feed.auth_ref} restSettings={detail.rest_settings} canEditEndpoint={detail.mock === true && detail.jobs.length === 0} testSource={detail.rest_settings ? source => testEndpoint({
                id: detail.feed.id,
                connector: "rest_candles",
                instrument: detail.feed.instrument,
                interval_minutes: detail.feed.interval_minutes,
                start: detail.feed.start,
                ...source,
              }) : undefined} setSource={setSource} setEnabled={setEnabled} remove={remove} />}
              {archive ? <dl className="grid grid-cols-2 gap-3 text-sm">
                <div><dt className="text-muted-foreground">Coverage</dt><dd>{formatCoverage(archive.covered_fraction)}</dd></div>
                <div><dt className="text-muted-foreground">Dataset ID</dt><dd className="break-all">{archive.dataset_id}</dd></div>
                <div><dt className="text-muted-foreground">Venue</dt><dd>{archive.feed.venue}</dd></div>
                <div><dt className="text-muted-foreground">Source</dt><dd>{archive.feed.source}</dd></div>
              </dl> : <>
                <dl className="grid grid-cols-2 gap-3 text-sm sm:grid-cols-3">
                  <div><dt className="text-muted-foreground">Last data</dt><dd>{formatUtc(detail.last_bucket_end)}<br />{formatAge(detail.data_age_seconds)}</dd></div>
                  <div><dt className="text-muted-foreground">Source round trip</dt><dd>{formatLatency(detail.source_rtt_ms)}</dd></div>
                </dl>
                {detail.clock_skew && <p className="text-sm text-caution">Clock skew detected in the source evidence.</p>}
                <Card>
                  <CardHeader><CardTitle>Freshness and ingest latency · 24h</CardTitle></CardHeader>
                  <CardContent>
                    {detail.history?.length ? (
                      <>
                        <p className="mb-2 text-xs text-muted-foreground">Dots mark recorded ingest latency (ms). Dashed data age (s) rises until a fetch records a newer bucket, then drops. Times are UTC.</p>
                        <ChartContainer config={chart} className="h-48 w-full">
                          <LineChart accessibilityLayer data={freshnessPlot(detail.history)}>
                            <CartesianGrid vertical={false} />
                            <XAxis dataKey="at_ms" type="number" domain={["dataMin", "dataMax"]} tickFormatter={ms => new Date(ms).toISOString().slice(11, 16)} />
                            <YAxis yAxisId="latency" width={54} tickMargin={4} tickFormatter={formatHistoryTick} />
                            <YAxis yAxisId="age" orientation="right" width={54} tickMargin={4} tickFormatter={formatHistoryTick} />
                            <ChartTooltip content={<ChartTooltipContent labelFormatter={(_label, items) => formatUtc(items[0]?.payload?.at_ms)} />} />
                            <Line yAxisId="latency" dataKey="ingest_latency_ms" stroke="var(--color-ingest_latency_ms)" strokeWidth={0} dot={{ r: 3, fill: "var(--color-ingest_latency_ms)" }} isAnimationActive={false} />
                            <Line yAxisId="age" dataKey="data_age_seconds" stroke="var(--color-data_age_seconds)" strokeDasharray="5 4" dot={false} isAnimationActive={false} />
                          </LineChart>
                        </ChartContainer>
                      </>
                    ) : <p className="text-sm text-muted-foreground">No time series available for this feed.</p>}
                  </CardContent>
                </Card>
                <Card>
                  <CardHeader><CardTitle>Job history</CardTitle></CardHeader>
                  <CardContent><JobTable jobs={detail.jobs} /></CardContent>
                </Card>
              </>}
              {archive && <>
                <DatasetControls label={archive.label} save={labelDataset} remove={removeDataset} />
                <Separator />
                <Tabs defaultValue="gaps">
                  <TabsList><TabsTrigger value="gaps">Gaps</TabsTrigger><TabsTrigger value="jobs">Job history</TabsTrigger><TabsTrigger value="quarantine">Quarantine</TabsTrigger></TabsList>
                  <TabsContent value="gaps" className="mt-2">
                  {archive.gapRanges || archive.buckets ? <GapList ranges={archive.gapRanges ?? gapRanges(archive.buckets?.gaps ?? [], detail.feed.interval_minutes)} /> : <p className="text-sm text-muted-foreground">{archive.error ?? "Gap data unavailable."}</p>}
                  </TabsContent>
                  <TabsContent value="jobs" className="mt-2"><JobTable jobs={detail.jobs.filter(job => job.scheduled_bucket_end_ms == null)} /></TabsContent>
                  <TabsContent value="quarantine" className="mt-2">
                  {archive.quarantine_reasons?.length ? <ul className="list-disc space-y-2 pl-5 text-sm">{archive.quarantine_reasons.map(reason => <li key={reason}>{reason}</li>)}</ul> : <p className="text-sm text-muted-foreground">No quarantine reasons recorded for this period.</p>}
                  </TabsContent>
                </Tabs>
              </>}
            </>
          )}
        </div>
      </SheetContent>
    </Sheet>
  )
}
