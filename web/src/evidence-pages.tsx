import { useState } from "react"
import { CartesianGrid, Line, LineChart, ReferenceDot, XAxis, YAxis } from "recharts"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { ChartContainer, ChartTooltip, ChartTooltipContent } from "@/components/ui/chart"
import { Progress } from "@/components/ui/progress"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { Evidence, JsonBlock, RawDetails } from "./lab-report-ui"
import { DashboardTable } from "./dashboard-table"
import type { ArchiveReport, Decision, Diagnostics, FunnelIdea, FunnelReport, Gate, RunDetail, Series } from "@/lib/lab-evidence"

function TimeSeries({ series }: { series: Series }) {
  const first = series.points[0]?.time_ms
  const last = series.points.at(-1)?.time_ms
  if (first === undefined || last === undefined) return null
  const start = BigInt(first)
  const data = series.points.map(point => ({ ...point, offset: Number(BigInt(point.time_ms) - start), plotValue: Number(point.value) }))
  return <Card>
    <CardHeader><CardTitle>{series.title}</CardTitle></CardHeader>
    <CardContent>
      <ChartContainer aria-label={series.title} className="h-52 w-full" config={{ plotValue: { label: series.title, color: "var(--chart-1)" } }}>
        <LineChart accessibilityLayer data={data} margin={{ left: 8, right: 12, top: 8 }}>
          <CartesianGrid vertical={false} />
          <XAxis type="number" dataKey="offset" domain={["dataMin", "dataMax"]} tickFormatter={offset => `+${offset} ms`} minTickGap={45} />
          <YAxis type="number" domain={["auto", "auto"]} width={66} tickFormatter={value => String(value)} />
          <ChartTooltip content={<ChartTooltipContent
            labelFormatter={(_label, items) => `${items[0]?.payload?.time_ms ?? ""} Unix ms`}
            formatter={(_value, _name, item) => <span>{item.payload.value}{item.payload.marker ? ` · ${item.payload.marker}` : ""}</span>}
          />} />
          <Line type="linear" dataKey="plotValue" stroke="var(--color-plotValue)" dot={data.length === 1} isAnimationActive={false} />
          {data.filter(point => point.marker).map(point => <ReferenceDot key={point.time_ms} x={point.offset} y={point.plotValue} r={5}
            fill={point.marker === "entry" ? "var(--chart-2)" : "var(--chart-3)"} stroke="var(--background)" />)}
        </LineChart>
      </ChartContainer>
      <p className="text-sm text-muted-foreground">{series.low} to {series.high} · {first}–{last} Unix ms · {data.length} points</p>
    </CardContent>
  </Card>
}

const stages = { analysed: "Analysed", filtered: "Filtered", passed: "Passed", executed: "Executed (paper)" }

function Decisions({ rows }: { rows: Decision[] }) {
  const [stage, setStage] = useState("all")
  const recordedStages = new Set(rows.map(row => row.stage))
  return <Card>
    <CardHeader className="flex flex-wrap items-center justify-between gap-2">
      <CardTitle>Decision log</CardTitle>
      <Select value={stage} onValueChange={setStage}>
        <SelectTrigger aria-label="Filter by recorded stage"><SelectValue /></SelectTrigger>
        <SelectContent>
          <SelectItem value="all">All stages</SelectItem>
          {Array.from(recordedStages, key => <SelectItem key={key} value={key}>{stages[key]}</SelectItem>)}
        </SelectContent>
      </Select>
    </CardHeader>
    <CardContent><DashboardTable data={rows.filter(row => stage === "all" || row.stage === stage)} empty="No decisions in this stage." columns={[
      { accessorKey: "time_ms", header: "Unix ms" },
      { accessorKey: "token", header: "Token" },
      { id: "stage", header: "Stage", cell: ({ row }) => stages[row.original.stage] },
      { id: "reason", header: "Reason", cell: ({ row }) => row.original.reason?.trim() ? row.original.reason : "—" },
    ]} /></CardContent>
  </Card>
}

function DataTable({ headers, rows }: { headers: string[]; rows: (string | number)[][] }) {
  return <Table>
    <TableHeader><TableRow>{headers.map(header => <TableHead key={header} scope="col">{header}</TableHead>)}</TableRow></TableHeader>
    <TableBody>{rows.map((row, index) => <TableRow key={index}>{row.map((cell, column) => (
      <TableCell key={column} className="whitespace-normal">{cell}</TableCell>
    ))}</TableRow>)}</TableBody>
  </Table>
}

function DiagnosticsView({ data }: { data: Diagnostics }) {
  if (!data.charts.length && !data.decisions.length && !data.histograms.length && !data.token_prices.length && !data.baseline) {
    return <p className="text-sm text-muted-foreground">No supported diagnostic fields in this outcome.</p>
  }
  return <div className="grid min-w-0 gap-4">
    {data.charts.length > 0 && <div className="grid min-w-0 gap-4 xl:grid-cols-2">{data.charts.map(series => <TimeSeries key={series.title} series={series} />)}</div>}
    {data.decisions.length > 0 && <Decisions rows={data.decisions} />}
    {data.histograms.map(({ title, bins }) => {
      const max = bins.reduce((largest, [, count]) => Math.max(largest, count), 1)
      return <Card key={title}>
        <CardHeader><CardTitle>{title}</CardTitle></CardHeader>
        <CardContent className="grid gap-3">{bins.map(([label, count]) => (
          <div className="grid grid-cols-[minmax(0,1fr)_minmax(2rem,30%)_3rem] items-center gap-3 text-sm" key={label}>
            <span className="break-words">{label}</span>
            <Progress aria-hidden value={100 * count / max} /><span className="text-right tabular-nums">{count}</span>
          </div>
        ))}</CardContent>
      </Card>
    })}
    {data.token_prices.length > 0 && <section className="grid gap-3">
      <h3 className="font-semibold">Token prices</h3>
      <p className="text-sm text-muted-foreground">Markers denote simulated entries and exits.</p>
      {data.token_prices.map(series => <TimeSeries key={series.title} series={series} />)}
    </section>}
    {data.baseline && <Card>
      <CardHeader><CardTitle>Null-baseline comparison</CardTitle></CardHeader>
      <CardContent><DataTable headers={["Case", data.baseline.metric]} rows={[["Strategy", data.baseline.strategy], ["Null baseline", data.baseline.baseline]]} /></CardContent>
    </Card>}
  </div>
}

function Archive({ report }: { report: ArchiveReport }) {
  switch (report.kind) {
    case "paper": return <DiagnosticsView data={report.diagnostics} />
    case "unavailable": return <p>{report.message}</p>
    case "cases": return <div className="grid gap-4">
      {report.groups.map(group => <section key={group.market ?? ""}>
        {group.market && <h3 className="font-semibold">{group.market}</h3>}
        {group.status && <p>Archived result · {group.status}</p>}
        <DataTable headers={["Case", "Net return (%)", "Drawdown (%)"]} rows={group.rows} />
      </section>)}
      <p className="text-sm text-muted-foreground">The archived case statistics contain no timestamped equity path.</p>
    </div>
    case "scenarios": return <>
      <p><Evidence value="SYNTHETIC" /> Accounting checks using invented inputs.</p>
      <DataTable headers={["Case", "Result", "Remark"]} rows={report.rows} />
      <RawDetails title="Archived study notes" text={report.notes} />
    </>
    case "synthetic": return <>
      <p><Evidence value="SYNTHETIC" /> Accounting checks using invented inputs.</p>
      <DataTable headers={["Case", "Checks passed", "Checks recorded"]} rows={report.rows} />
    </>
  }
}

export function RunPage({ run }: { run: RunDetail }) {
  const summary = run.summary
  const calibration = <a className="underline underline-offset-4" href={`/api/lab/calibration/${encodeURIComponent(summary.id)}`}>Calibration</a>
  if (run.kind === "dashboard") return <Card>
    <CardHeader><CardTitle>Dashboard backtest</CardTitle></CardHeader>
    <CardContent className="grid gap-3 text-sm">
      <p><Evidence value={summary.evidence} /> Trial {run.trial_number} · Strategy {run.strategy_id}</p>
      <p>{calibration}</p>
      <RawDetails title="Recorded inputs" text={run.inputs_json} />
      {run.outcome_json === null ? <p>Awaiting a terminal result</p> : <JsonBlock text={run.outcome_json} />}
    </CardContent>
  </Card>
  return <>
    <Card>
      <CardHeader><CardTitle>{summary.study ?? "Registry study"}</CardTitle></CardHeader>
      <CardContent className="grid gap-2 text-sm">
        <p><Evidence value={summary.evidence} /> {run.kind === "native" ? run.evidence_reason : "Imported legacy study"}</p>
        <p>Trials: {summary.recorded_trials === null ? "see archived ledger index" : `${summary.recorded_trials} recorded / ${summary.declared_cells} declared cells`}. Inherited trials: {summary.inherited_trials}.</p>
        <p>{calibration}</p>
        {run.kind === "native" && <>
          <p>Frozen at {run.created_at_ms} Unix ms</p>
          <p>Declaration SHA-256 <code className="break-all">{run.declaration_sha256}</code></p>
          <p>Evaluator SHA-256 <code className="break-all">{run.evaluator_sha256}</code></p>
        </>}
      </CardContent>
    </Card>
    {run.kind === "native" ? run.cells.map(cell => (
      <section key={cell.id} className="grid min-w-0 gap-3">
        <h2 className="text-lg font-semibold">{cell.id}</h2>
        {cell.coverage_href && <p><a className="underline underline-offset-4" href={cell.coverage_href}>Dataset coverage</a></p>}
        <RawDetails title="Frozen inputs" text={cell.inputs_json} />
        {cell.diagnostics && <DiagnosticsView data={cell.diagnostics} />}
        {cell.outcome_json === null ? <p>Pending</p> : cell.diagnostics
          ? <RawDetails title="Raw outcome" text={cell.outcome_json} />
          : <JsonBlock text={cell.outcome_json} />}
      </section>
    )) : <>
      {run.reports.length === 0 && <p>No supported result report in this snapshot.</p>}
      {run.reports.map(({ source, report }) => <Card key={source}>
        <CardHeader><CardTitle className="break-all">{source}</CardTitle></CardHeader>
        <CardContent className="grid gap-3"><Archive report={report} /></CardContent>
      </Card>)}
      <RawDetails title="Archive metadata and ledger index" text={run.archive_json} />
    </>}
  </>
}

function GateFailures({ gates, labels, delayed = false }: { gates: Record<string, Gate>; labels: FunnelReport["gate_labels"]; delayed?: boolean }) {
  return <ul className="ml-4 grid list-disc gap-1">{labels.map(([key, label]) => {
    const gate = gates[key]
    if (!gate || gate.status === "PASS") return null
    return <li key={key}>{label} · {gate.status === "CONTAMINATED" && <Evidence value="CONTAMINATED" />} {gate.reason ?? "Threshold missed"}
      {!delayed && key === "look_ahead" && gate.shifted_gates && <>
        <p>Failed delayed replay checks</p><GateFailures gates={gate.shifted_gates} labels={labels} delayed />
      </>}
    </li>
  })}</ul>
}

function Ladder({ gate }: { gate: Gate }) {
  const value = gate.value
  return <section className="grid gap-2">
    <h4 className="font-semibold">Baseline ladder · {gate.status ?? "—"}</h4>
    {value && Array.isArray(value.rules) && <>
      <p>Excess over {value.best_rule ?? "—"}: {value.excess_net ?? "—"} · Required: &gt; {gate.threshold?.excess_net_gt ?? "—"}</p>
      <DataTable headers={["Rule", "Net total", "Net by window (1–6)"]} rows={[
        ["Candidate", value.candidate_net ?? "—", value.candidate_net_by_window?.join(" · ") ?? ""],
        ...value.rules.map(rule => [rule.rule, rule.net, rule.net_by_window?.join(" · ") ?? ""]),
      ]} />
    </>}
  </section>
}

function JournalIdea({ entry, labels }: { entry: FunnelIdea; labels: FunnelReport["gate_labels"] }) {
  const { idea, verdict } = entry
  const gates = verdict?.gates
  const ladder = gates?.["beats-ladder"]
  return <details className="rounded-md border p-3 text-sm">
    <summary className="cursor-pointer space-x-2"><strong>{idea.id}</strong> <Evidence value={entry.status} /></summary>
    <div className="mt-3 grid gap-2">
      <p>{idea.hypothesis}</p>
      <p><strong>Rationale</strong> {idea.rationale}</p>
      <p><strong>Failure mode</strong> {idea.failure_mode}</p>
      <p>Declaration SHA-256 <code className="break-all">{entry.declaration_sha256}</code></p>
      <p>Trials to date at writing: {entry.written_n}{entry.started_n !== null && ` · at trial start: ${entry.started_n}`}</p>
      {idea.proposer_model != null && idea.knowledge_cutoff != null
        ? <p>Proposer <strong>{idea.proposer_model}</strong> · Knowledge cutoff <code>{idea.knowledge_cutoff}</code> (UTC Unix ms)</p>
        : <p>Proposer knowledge cutoff unavailable in legacy journal record.</p>}
      {gates && <GateFailures gates={gates} labels={labels} />}
      {ladder && <Ladder gate={ladder} />}
      <RawDetails title="Frozen inputs" text={entry.inputs_json} />
    </div>
  </details>
}

export function StudyGateResults({ report, declaration }: { report: FunnelReport; declaration: string }) {
  const entries = report.runs.flatMap(run => run.ideas
    .filter(entry => entry.declaration_sha256 === declaration)
    .map(entry => ({ run: run.run, entry })))
  if (!entries.length) return <p className="text-sm text-muted-foreground">No gate results are journaled for this declaration.</p>
  return <div className="grid gap-3">{entries.map(({ run, entry }) =>
    <JournalIdea key={run} entry={entry} labels={report.gate_labels} />,
  )}</div>
}

export function FunnelPage({ report }: { report: FunnelReport }) {
  const [status, setStatus] = useState("all")
  const statuses = [...new Set(report.runs.flatMap(run => run.ideas.map(entry => entry.status)))].sort()
  if (report.runs.length === 0) return <p>No hypotheses journaled in this snapshot.</p>
  return <>
    <div className="flex items-center gap-3">
      <label htmlFor="gate-status" className="text-sm">Gate status</label>
      <Select value={status} onValueChange={setStatus}>
        <SelectTrigger id="gate-status"><SelectValue /></SelectTrigger>
        <SelectContent>
          <SelectItem value="all">All statuses</SelectItem>
          {statuses.map(value => <SelectItem key={value} value={`status:${value}`}>{value}</SelectItem>)}
        </SelectContent>
      </Select>
    </div>
    {report.runs.filter(run => status === "all" || run.ideas.some(entry => `status:${entry.status}` === status)).map(run => <Card key={run.run}>
    <CardHeader><CardTitle>{run.run}</CardTitle>
      <p className="text-sm text-muted-foreground">Bar lengths use log₁₀(count + 1). The final stage requires all declared gates.</p>
    </CardHeader>
    <CardContent className="grid gap-3">
      <ol className="grid gap-3">{run.stages.map(stage => <li key={stage.label} className="grid gap-1">
        <div className="flex justify-between gap-4 text-sm"><span>{stage.label}</span><strong>{stage.count}</strong></div>
        <Progress aria-hidden value={Number(stage.percent)} />
      </li>)}</ol>
      <h2 className="mt-3 font-semibold">Journal and rejection reasons</h2>
      {run.ideas.filter(entry => status === "all" || `status:${entry.status}` === status).map(entry => <JournalIdea key={entry.declaration_sha256} entry={entry} labels={report.gate_labels} />)}
    </CardContent>
  </Card>)}</>
}
