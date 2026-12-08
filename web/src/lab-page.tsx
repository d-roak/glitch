import { useEffect, useState } from "react"
import type { LegacyColumnDef as ColumnDef } from "@tanstack/react-table/legacy"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Evidence, JsonBlock, RawDetails } from "./lab-report-ui"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { Progress } from "@/components/ui/progress"
import { Skeleton } from "@/components/ui/skeleton"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { FunnelPage, RunPage } from "./evidence-pages"
import { DashboardTable } from "./dashboard-table"
import { readLab, type Comparison, type LabPath, type LedgerEntry, type MakerReport, type RunSummary, type SeriesQuality } from "@/lib/lab-api"

function RunsTable({ runs, studyIndex, demo }: { runs: RunSummary[]; studyIndex: boolean; demo: boolean }) {
  const columns: ColumnDef<RunSummary>[] = [
    { id: "run", header: "Run", cell: ({ row }) => {
      const run = row.original
      const label = `Run ${run.id}`
      return demo && run.id !== "2" ? label : <a className="underline underline-offset-4" href={`/run/${encodeURIComponent(run.id)}`}>{label}</a>
    } },
    { id: "evidence", header: "Evidence", cell: ({ row }) => <Evidence value={row.original.evidence} /> },
    { id: "trials", header: "Trial record", cell: ({ row }) => {
      const run = row.original
      return <span className="whitespace-normal">
        {run.recorded_trials === null ? "See archived ledger index." : `${run.recorded_trials} recorded / ${run.declared_cells} declared cells.`}
        {" "}Inherited trials: {run.inherited_trials}.
      </span>
    } },
  ]
  if (!studyIndex) columns.splice(1, 0, { accessorKey: "study", header: "Study", cell: ({ row }) => row.original.study ?? "Registry study" })
  return <DashboardTable data={runs} columns={columns} empty="No supported runs in this snapshot." />
}

function Studies({ runs, quality, maker, demo }: { runs: RunSummary[]; quality: boolean; maker: boolean; demo: boolean }) {
  const native = runs.filter(run => run.study === null)
  const imported = new Map<string, RunSummary[]>()
  for (const run of runs) {
    if (run.study === null) continue
    const versions = imported.get(run.study) ?? []
    versions.push(run)
    imported.set(run.study, versions)
  }
  return <>
    <Card>
      <CardHeader><CardTitle>Registry studies</CardTitle></CardHeader>
      <CardContent><RunsTable runs={native} studyIndex demo={demo} /></CardContent>
    </Card>
    {imported.size > 0 && <h2 className="text-lg font-semibold">Imported studies</h2>}
    {Array.from(imported).sort(([a], [b]) => a.localeCompare(b)).map(([study, versions]) => (
      <Card key={study}>
        <CardHeader><CardTitle>{study}</CardTitle></CardHeader>
        <CardContent><RunsTable runs={[...versions].reverse()} studyIndex demo={demo} /></CardContent>
      </Card>
    ))}
    <div className="flex flex-wrap gap-4 text-sm">
      <a className="underline underline-offset-4" href="/funnel">Hypothesis funnel</a>
      {quality && <a className="underline underline-offset-4" href="/series-quality">Series quality</a>}
      {maker && <a className="underline underline-offset-4" href="/maker-competition">Maker competition</a>}
    </div>
  </>
}

function Ledger({ trials, inspections }: { trials: LedgerEntry[]; inspections: LedgerEntry[] }) {
  return <Tabs defaultValue="trials">
    <TabsList>
      <TabsTrigger value="trials">Trial ledger ({trials.length})</TabsTrigger>
      <TabsTrigger value="inspections">Inspection ledger ({inspections.length})</TabsTrigger>
    </TabsList>
    {([["trials", trials], ["inspections", inspections]] as const).map(([tab, entries]) => (
      <TabsContent key={tab} value={tab} className="grid gap-3">
        {entries.length === 0 && <p className="p-3 text-sm text-muted-foreground">No entries.</p>}
        {entries.map(entry => <Card key={entry.id}>
          <CardHeader><CardTitle>Entry {entry.id} · {entry.created_at_ms} Unix ms</CardTitle></CardHeader>
          <CardContent><JsonBlock text={entry.payload_json} /></CardContent>
        </Card>)}
      </TabsContent>
    ))}
  </Tabs>
}

function Compare({ report }: { report: Comparison }) {
  const maxN = report.rows.reduce((max, row) => Math.max(max, Number(row.n)), 1)
  const columns: ColumnDef<Comparison["rows"][number]>[] = [
    { accessorKey: "id", header: "Run" },
    { id: "n", header: "N", cell: ({ row }) => <div className="flex items-center gap-2">
      {row.original.n}
      <Progress aria-hidden className="w-20 [&_[data-slot=progress-indicator]]:bg-chart-1" value={100 * Number(row.original.n) / maxN} />
    </div> },
    { id: "score", header: report.metric, cell: ({ row }) => row.original.score ?? "Unavailable" },
    { accessorKey: "note", header: "Notes", cell: ({ row }) => <span className="whitespace-pre-line">{row.original.note}</span> },
  ]
  return <Card>
    <CardHeader><CardTitle>{report.study}</CardTitle>
      <p className="text-sm text-muted-foreground">Selection adjustment: {report.selection_adjustment}. N counts {report.sample_unit}.</p>
    </CardHeader>
    <CardContent><DashboardTable columns={columns} data={report.rows} empty="No comparison rows." /></CardContent>
  </Card>
}

function MakerCompetition({ report }: { report: MakerReport }) {
  return <>
    <Card>
      <CardHeader><CardTitle><Evidence value="HYPOTHETICAL" /></CardTitle></CardHeader>
      <CardContent className="grid gap-2 text-sm text-muted-foreground">
        <p>Engine <code>{report.engine_id}</code> · Input SHA-256 <code className="break-all">{report.input_sha256}</code></p>
        <p>Seed {report.model.seed} · Declared intensity {report.model.intensity_bps} bps · Arrival rate {report.model.arrival_rate_ppm_per_second} ppm/s · Competitor size {report.model.competitor_lots} lots</p>
        <p>Net profit includes the reserve for losses from blocked baseline fills. Fill counts are hypothetical and exclude blocked episodes.</p>
      </CardContent>
    </Card>
    {report.strategies.map(strategy => (
      <Card key={strategy.id}>
        <CardHeader><CardTitle>{strategy.id}</CardTitle>
          <p>Positive profit at 1x · {strategy.stress_gate_passed === null ? "Disabled" : strategy.stress_gate_passed ? "Pass" : "Fail"}</p>
        </CardHeader>
        <CardContent><DashboardTable data={strategy.levels} empty="No levels." columns={[
          { accessorKey: "relative_intensity", header: "Intensity" },
          { accessorKey: "net_profit", header: `Net profit (${strategy.quote_unit})` },
          { accessorKey: "fill_count", header: "Fills" },
          { accessorKey: "blocked_loss_reserve", header: "Blocked loss reserve" },
        ]} /></CardContent>
      </Card>
    ))}
  </>
}

type Loaded = { [P in LabPath]: { path: P } & Awaited<ReturnType<typeof readLab<P>>> }[LabPath]

function Report({ result }: { result: Loaded }) {
  if (!result.data) return <Alert><AlertTitle>Report unavailable</AlertTitle><AlertDescription>This report is not configured in the Lab snapshot.</AlertDescription></Alert>
  switch (result.path) {
    case "/studies":
      return <Studies runs={result.data.runs} quality={result.data.series_quality} maker={result.data.maker_competition} demo={result.demo} />
    case "/runs":
      return <Card><CardContent><RunsTable runs={result.data.runs} demo={result.demo} studyIndex={false} /></CardContent></Card>
    case "/ledger":
      return <Ledger {...result.data} />
    case "/compare":
      return <Compare report={result.data} />
    case "/series-quality":
      return <Card>
        <CardHeader><CardTitle><Evidence value={result.data.status.toUpperCase()} /></CardTitle></CardHeader>
        <CardContent className="grid gap-3 text-sm">
          <p>Source SHA-256 <code className="break-all">{result.data.source_sha256}</code></p>
          {result.data.status === "validated"
            ? <p>Instruments in the validated census: {result.data.instrument_count}</p>
            : <p>Reason: {result.data.reason.replaceAll("_", " ")}
                {result.data.instrument !== null && ` · Instrument: ${result.data.instrument}`}
                {result.data.row !== null && ` · Row index: ${result.data.row}`}
              </p>}
          <RawDetails title="Raw report" text={result.raw} />
        </CardContent>
      </Card>
    case "/maker-competition":
      return <MakerCompetition report={result.data} />
    case "/funnel":
      return <FunnelPage report={result.data} />
    default:
      return <RunPage run={result.data} />
  }
}

export function LabPage({ path }: { path: LabPath }) {
  const [result, setResult] = useState<Loaded | null>(null)
  const [error, setError] = useState<string | null>(null)
  useEffect(() => {
    const controller = new AbortController()
    void readLab(path, controller.signal).then(data => {
      if (!controller.signal.aborted) setResult({ path, ...data } as Loaded)
    }).catch((failure: unknown) => {
      if (!controller.signal.aborted) setError(failure instanceof Error ? failure.message : String(failure))
    })
    return () => controller.abort()
  }, [path])
  if (error) return <Alert variant="destructive"><AlertTitle>Lab request failed</AlertTitle><AlertDescription>{error}</AlertDescription></Alert>
  if (!result) return <Skeleton className="h-64 w-full" />
  return <>
    {result.mock && <Alert><AlertTitle>MOCK DATA</AlertTitle><AlertDescription>Synthetic report inputs for dashboard testing.</AlertDescription></Alert>}
    {result.demo && <Alert><AlertTitle>DEMO DATA</AlertTitle><AlertDescription>The Lab API is unavailable. These examples are synthetic.</AlertDescription></Alert>}
    <Report result={result} />
  </>
}
