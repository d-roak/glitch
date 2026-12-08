import { lazy, Suspense, useEffect, useState } from "react"
import type { LegacyColumnDef as ColumnDef } from "@tanstack/react-table/legacy"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Skeleton } from "@/components/ui/skeleton"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { DashboardTable } from "./dashboard-table"
import type { LabRoute as Route } from "./lib/lab-routes"

const SampleChart = lazy(() => import("./lab-sample-chart"))

type Run = {
  id: string
  study: string | null
  evidence: "STALE" | "EXPLORATORY" | "PROSPECTIVE" | "SYNTHETIC"
  recorded_trials: number | null
  declared_trials: number | null
}
type Entry = { id: string; created_at_ms: number; payload_json: string }
type ComparisonRow = { id: string; n: number; score: string | null; note: string | null }
type Comparison = { study: string; metric: string; sample_unit: string; selection_adjustment: string; rows: ComparisonRow[] }
type SeriesQuality = { status: string; [field: string]: unknown }

type LabData = {
  "/studies": { runs: Run[]; maker_competition_available: boolean }
  "/runs": { runs: Run[] }
  "/ledger": { trials: Entry[]; inspections: Entry[] }
  "/compare": Comparison | null
  "/series-quality": SeriesQuality | null
}

const exampleRuns: Run[] = [
  { id: "2", study: null, evidence: "EXPLORATORY", recorded_trials: 1, declared_trials: 2 },
  { id: "1", study: "Example imported study", evidence: "STALE", recorded_trials: null, declared_trials: null },
]

const demo: LabData = {
  "/studies": { runs: exampleRuns, maker_competition_available: false },
  "/runs": { runs: exampleRuns },
  "/ledger": { trials: [{ id: "1", created_at_ms: 1735689600000, payload_json: '{"example":"trial record"}' }], inspections: [] },
  "/compare": {
    study: "Example comparison", metric: "Net return (%)", sample_unit: "daily pairs",
    selection_adjustment: "unadjusted",
    rows: [
      { id: "Example evaluated run", n: 12, score: "-1.08", note: null },
      { id: "Example unavailable run", n: 0, score: null, note: "No data" },
    ],
  },
  "/series-quality": { schema_version: 1, live_eligible: false, status: "validated", instrument_count: 2 },
}

type Result<T> = { data: T; demo: boolean } | { error: string }

function useLabData<R extends Route>(route: R) {
  const [result, setResult] = useState<Result<LabData[R]> | null>(null)
  useEffect(() => {
    const controller = new AbortController()
    async function load() {
      try {
        const response = await fetch(`/api/lab${route}`, { signal: controller.signal })
        if (response.status === 404 || (response.ok && response.headers.get("content-type")?.includes("text/html"))) {
          setResult({ data: demo[route], demo: true })
          return
        }
        if (!response.ok) throw new Error(`Lab API returned HTTP ${response.status}.`)
        const data = await response.json() as LabData[R]
        setResult({ data, demo: false })
      } catch (error) {
        if (!controller.signal.aborted) setResult({ error: error instanceof Error ? error.message : String(error) })
      }
    }
    void load()
    return () => controller.abort()
  }, [route])
  return result
}

export function LabPage({ route }: { route: Route }) {
  const result = useLabData(route)
  if (!result) return <Skeleton className="h-48 w-full" aria-label="Loading research snapshot" />
  if ("error" in result) {
    return <Alert variant="destructive"><AlertTitle>Lab request failed</AlertTitle><AlertDescription>{result.error}</AlertDescription></Alert>
  }
  return (
    <>
      {result.demo && <Alert><AlertTitle>DEMO DATA</AlertTitle><AlertDescription>The lab API is unavailable. These example records are synthetic.</AlertDescription></Alert>}
      <LabContent route={route} result={result} />
    </>
  )
}

function LabContent({ route, result }: { route: Route; result: { data: LabData[Route]; demo: boolean } }) {
  // The route selects both the endpoint and the shape used here.
  const data = result.data
  if (route === "/compare") return <Compare report={data as Comparison | null} />
  if (route === "/series-quality") return <Series report={data as SeriesQuality | null} />
  if (route === "/ledger") return <Ledger {...data as LabData["/ledger"]} />
  if (route === "/studies") {
    const { runs, maker_competition_available } = data as LabData["/studies"]
    return (
      <>
        {!result.demo && <nav aria-label="Archived reports" className="flex flex-wrap gap-4 text-sm">
          <a className="underline underline-offset-4" href="/studies/funnel">Hypothesis funnel</a>
          {maker_competition_available && <a className="underline underline-offset-4" href="/studies/maker-competition">Maker competition</a>}
        </nav>}
        <Runs runs={runs} grouped demo={result.demo} />
      </>
    )
  }
  return <Runs runs={(data as LabData["/runs"]).runs} grouped={false} demo={result.demo} />
}

function Runs({ runs, grouped, demo }: { runs: Run[]; grouped: boolean; demo: boolean }) {
  const columns: ColumnDef<Run>[] = [
    { id: "id", header: "Run", cell: ({ row }) => {
      const label = `Run ${row.original.id}`
      return demo ? label : <a className="underline underline-offset-4" href={`/studies/run/${encodeURIComponent(row.original.id)}`}>{label}</a>
    } },
    { id: "study", header: "Study", cell: ({ row }) => row.original.study ?? "Registry study" },
    { id: "evidence", header: "Evidence", cell: ({ row }) => (
      <Badge variant={row.original.evidence === "STALE" ? "secondary" : "outline"}>{row.original.evidence}</Badge>
    ) },
    { id: "trials", header: "Trials", cell: ({ row }) => {
      const { recorded_trials, declared_trials } = row.original
      return recorded_trials === null ? "See archived ledger index" : `${recorded_trials} recorded / ${declared_trials} declared cells`
    } },
  ]
  const sections = grouped ? [
    { title: "Registry studies", runs: runs.filter(run => run.study === null) },
    { title: "Imported studies", runs: runs.filter(run => run.study !== null) },
  ] : [{ title: "Registry runs", runs }]
  return sections.map(section => (
    <Card key={section.title}>
      <CardHeader><CardTitle>{section.title}</CardTitle><CardDescription>Inherited trials: unknown.</CardDescription></CardHeader>
      <CardContent><DashboardTable columns={columns} data={section.runs} empty="No runs in this snapshot." /></CardContent>
    </Card>
  ))
}

const ledgerColumns: ColumnDef<Entry>[] = [
  { id: "id", accessorKey: "id", header: "Entry" },
  { id: "time", accessorKey: "created_at_ms", header: "Time (Unix ms)" },
  { id: "record", header: "Record", cell: ({ row }) => (
    <details>
      <summary className="cursor-pointer">View archived payload</summary>
      <pre className="mt-2 max-w-[60ch] break-all whitespace-pre-wrap text-xs">{row.original.payload_json}</pre>
    </details>
  ) },
]

function Ledger({ trials, inspections }: LabData["/ledger"]) {
  return (
    <Tabs defaultValue="trials">
      <TabsList><TabsTrigger value="trials">Trial ledger</TabsTrigger><TabsTrigger value="inspections">Inspection ledger</TabsTrigger></TabsList>
      <TabsContent value="trials"><Card><CardContent><DashboardTable columns={ledgerColumns} data={trials} empty="No trial entries." /></CardContent></Card></TabsContent>
      <TabsContent value="inspections"><Card><CardContent><DashboardTable columns={ledgerColumns} data={inspections} empty="No inspection entries." /></CardContent></Card></TabsContent>
    </Tabs>
  )
}

function Compare({ report }: { report: Comparison | null }) {
  if (!report) return <p className="text-sm text-muted-foreground">No comparison configured for this snapshot.</p>
  const columns: ColumnDef<ComparisonRow>[] = [
    { id: "id", accessorKey: "id", header: "Run" },
    { id: "n", accessorKey: "n", header: "N" },
    { id: "score", header: report.metric, cell: ({ row }) => row.original.score ?? "Unavailable" },
    { id: "note", accessorKey: "note", header: "Notes" },
  ]
  return (
    <Card>
      <CardHeader><CardTitle>{report.study}</CardTitle><CardDescription>Selection adjustment: {report.selection_adjustment}. N counts {report.sample_unit}.</CardDescription></CardHeader>
      <CardContent className="space-y-4">
        <DashboardTable columns={columns} data={report.rows} empty="No comparison rows." />
        <Suspense fallback={<Skeleton className="h-48 w-full" />}><SampleChart rows={report.rows} /></Suspense>
      </CardContent>
    </Card>
  )
}

const qualityColumns: ColumnDef<[string, unknown]>[] = [
  { id: "field", header: "Field", cell: ({ row }) => row.original[0].replaceAll("_", " ") },
  { id: "value", header: "Value", cell: ({ row }) => <pre className="break-all whitespace-pre-wrap text-xs">{JSON.stringify(row.original[1], null, 2)}</pre> },
]

function Series({ report }: { report: SeriesQuality | null }) {
  if (!report) return <p className="text-sm text-muted-foreground">No series archive configured for this snapshot.</p>
  const { status, ...fields } = report
  return (
    <Card>
      <CardHeader><CardTitle><Badge variant={status === "quarantined" ? "destructive" : "outline"}>{status.toUpperCase()}</Badge></CardTitle></CardHeader>
      <CardContent><DashboardTable columns={qualityColumns} data={Object.entries(fields)} empty="No archive details." /></CardContent>
    </Card>
  )
}
