import { Line, LineChart, XAxis, YAxis } from "recharts"
import { Badge } from "@/components/ui/badge"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { ChartContainer, ChartTooltip, ChartTooltipContent } from "@/components/ui/chart"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import type { Backtest, Point, RunState } from "@/lib/strategies-api"

export function RunStatus({ state, mock }: { state: RunState; mock: boolean }) {
  return <span className="inline-flex gap-2">
    <Badge variant={state === "failed" ? "destructive" : "secondary"}>{state}</Badge>
    {mock && <Badge variant="outline">MOCK</Badge>}
  </span>
}

function Series({ label, points, color }: { label: string; points: Point[]; color: string }) {
  return <figure className="min-w-0">
    <figcaption className="mb-2 text-sm font-medium">{label}</figcaption>
    {points.length === 0 ? <p className="text-sm text-muted-foreground">No points recorded.</p> :
      <ChartContainer aria-label={label} config={{ v: { label, color } }} className="h-48 w-full">
        <LineChart accessibilityLayer data={points.map(({ t, v }) => ({ t: String(t), v: Number(v) }))}>
          <XAxis dataKey="t" minTickGap={30} tickMargin={8} />
          <YAxis width={72} domain={["auto", "auto"]} tickFormatter={value => Number(value).toLocaleString(undefined, { maximumSignificantDigits: 5 })} />
          <ChartTooltip content={<ChartTooltipContent />} />
          <Line dataKey="v" stroke="var(--color-v)" isAnimationActive={false} dot={points.length === 1} />
        </LineChart>
      </ChartContainer>}
  </figure>
}

function Fills({ fills }: { fills: Backtest["fills"] }) {
  const keys = [...new Set(fills.flatMap(fill => Object.keys(fill)))]
  return <details>
    <summary className="cursor-pointer text-sm font-medium">Fills ({fills.length})</summary>
    {keys.length === 0 ? <p className="mt-2 text-sm text-muted-foreground">No fills recorded.</p> :
      <Table>
        <TableHeader><TableRow>{keys.map(key => <TableHead key={key}>{key.replaceAll("_", " ")}</TableHead>)}</TableRow></TableHeader>
        <TableBody>{fills.map((fill, index) => <TableRow key={index}>
          {keys.map(key => <TableCell key={key}>{typeof fill[key] === "string" ? fill[key] : JSON.stringify(fill[key]) ?? "—"}</TableCell>)}
        </TableRow>)}</TableBody>
      </Table>}
  </details>
}

export function StrategyResult({ run }: { run: Backtest }) {
  const metrics = run.summary && [
    ["Net return", run.summary.net_return], ["Max drawdown", run.summary.max_drawdown],
    ["Trades", run.summary.trades], ["Sharpe", run.summary.sharpe ?? "—"],
  ]
  const log = typeof run.log === "string" ? run.log : run.log.join("\n")
  return <Card className="min-w-0">
    <CardHeader>
      <CardTitle className="flex flex-wrap items-center gap-2">Trial #{run.trial_number} <RunStatus state={run.state} mock={run.mock} /></CardTitle>
    </CardHeader>
    <CardContent className="grid gap-5">
      {run.error && <p className="break-words text-sm text-destructive">{run.error}</p>}
      {metrics && <dl className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        {metrics.map(([label, value]) => <div key={label} className="min-w-0">
          <dt className="text-xs text-muted-foreground">{label}</dt>
          <dd className="break-all font-mono text-sm">{value}</dd>
        </div>)}
      </dl>}
      {run.state === "done" && <>
        {!run.summary?.metrics?.length && <p className="text-sm text-muted-foreground">Radar metrics are unavailable for this trial.</p>}
        <Series label="Equity" points={run.equity} color="var(--chart-1)" />
        <Series label="Drawdown" points={run.drawdown} color="var(--chart-2)" />
        <Fills fills={run.fills} />
      </>}
      <details open={run.state === "queued" || run.state === "running" || run.state === "failed"}>
        <summary className="cursor-pointer text-sm font-medium">Run log</summary>
        <pre className="mt-2 max-h-56 overflow-auto whitespace-pre-wrap break-words rounded-md border bg-muted p-3 text-xs" tabIndex={0}>{log || "No log output recorded."}</pre>
      </details>
      {(run.strategy_sha256 || run.data_sha256) && <details>
        <summary className="cursor-pointer text-sm font-medium">Provenance</summary>
        <dl className="mt-2 break-all text-xs">
          <dt>Strategy SHA-256</dt><dd className="font-mono text-muted-foreground">{run.strategy_sha256 ?? "Unavailable"}</dd>
          <dt className="mt-2">Data SHA-256</dt><dd className="font-mono text-muted-foreground">{run.data_sha256 ?? "Unavailable"}</dd>
        </dl>
      </details>}
    </CardContent>
  </Card>
}
