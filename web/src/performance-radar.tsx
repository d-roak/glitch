import { PolarAngleAxis, PolarGrid, PolarRadiusAxis, Radar, RadarChart } from "recharts"
import { Badge } from "@/components/ui/badge"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { ChartContainer, ChartTooltip } from "@/components/ui/chart"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import type { Backtest, PerformanceMetric } from "@/lib/strategies-api"

const seriesColors = ["oklch(0.78 0.13 190)", "oklch(0.78 0.15 75)"]

const formatters = {
  percent: new Intl.NumberFormat(undefined, { style: "percent", maximumSignificantDigits: 5 }),
  ratio: new Intl.NumberFormat(undefined, { maximumSignificantDigits: 5 }),
}

function RawMetric({ metric }: { metric: PerformanceMetric | undefined }) {
  if (metric && metric.value !== null) return <span className="font-mono">{formatters[metric.unit].format(metric.value)}</span>
  return <span className="text-muted-foreground">Missing · {metric?.reason ?? "Metric unavailable."}</span>
}

interface Vertex {
  x: number
  y: number
  value?: number | null
}

function RadarTrace({ points = [], color }: { points?: Vertex[]; color: string }) {
  // Recharts assigns a center coordinate to a null value. Draw only the edges
  // whose endpoints exist, and fill the polygon only for a complete series.
  const path = points.flatMap((point, index) => {
    const next = points[(index + 1) % points.length]
    return point.value == null || next?.value == null ? [] : [`M${point.x},${point.y}L${next.x},${next.y}`]
  }).join(" ")
  const complete = points.length > 2 && points.every(point => point.value != null)
  return <g>
    {complete && <polygon points={points.map(point => `${point.x},${point.y}`).join(" ")} fill={color} fillOpacity={0.14} />}
    <path d={path} fill="none" stroke={color} strokeWidth={2} />
    {points.map((point, index) => point.value == null ? null :
      <circle key={index} cx={point.x} cy={point.y} r={3} fill={color} />)}
  </g>
}

export function PerformanceRadar({ runs }: { runs: Backtest[] }) {
  const series = runs.map((run, index) => ({
    id: `run${index}`,
    label: `Trial #${run.trial_number}`,
    color: seriesColors[index],
    run,
    metrics: new Map(run.summary?.metrics?.map(metric => [metric.key, metric])),
  }))
  const axes = [...new Map(series.flatMap(item => [...item.metrics])).values()]
  const rows = axes.map(axis => ({
    key: axis.key,
    label: axis.label,
    axisLabel: series.some(item => item.metrics.get(axis.key)?.score == null) ? `${axis.label} *` : axis.label,
    ...Object.fromEntries(series.map(item => [item.id, item.metrics.get(axis.key)?.score ?? null])),
  }))
  return <Card className="min-w-0">
    <CardHeader>
      <CardTitle>Backtest performance</CardTitle>
      <ul className="flex flex-wrap gap-x-5 gap-y-2 text-sm" aria-label="Compared trials">
        {series.map(item => <li key={item.id} className="flex items-center gap-2">
          <span aria-hidden="true" className="size-2 rounded-full" style={{ backgroundColor: item.color }} />
          {item.label} · {item.run.summary?.trades} trades
          {item.run.mock && <Badge variant="outline">MOCK</Badge>}
        </li>)}
      </ul>
    </CardHeader>
    <CardContent className="grid items-center gap-4 xl:grid-cols-2">
      <div className="min-w-0">
        <ChartContainer aria-label="Backtest metric scores from 0 to 1"
          config={Object.fromEntries(series.map(({ id, label, color }) => [id, { label, color }]))}
          className="h-72 min-w-0 w-full">
          <RadarChart accessibilityLayer data={rows} outerRadius="61%">
            <PolarGrid stroke="var(--border)" />
            <PolarAngleAxis dataKey="axisLabel" tick={{ fill: "var(--muted-foreground)", fontSize: 11 }} />
            <PolarRadiusAxis domain={[0, 1]} tickCount={5} axisLine={false} tick={false} />
            <ChartTooltip filterNull={false} content={({ active, payload }) => {
              const row = rows.find(candidate => candidate.key === payload?.[0]?.payload?.key)
              if (!active || !row) return null
              return <div className="grid gap-1 rounded-md border bg-background p-2 text-xs shadow">
                <strong>{row.label}</strong>
                {series.map(item => <div key={item.id}>{item.label} · <RawMetric metric={item.metrics.get(row.key)} /></div>)}
              </div>
            }} />
            {series.map(item => <Radar key={item.id} dataKey={item.id} name={item.label}
              stroke={`var(--color-${item.id})`} activeDot={false} isAnimationActive={false}
              shape={({ points }) => <RadarTrace points={points} color={`var(--color-${item.id})`} />} />)}
          </RadarChart>
        </ChartContainer>
        {rows.some(row => row.axisLabel !== row.label) &&
          <p className="text-center text-xs text-muted-foreground">* Missing in at least one trial</p>}
      </div>
      <Table>
        <TableHeader><TableRow><TableHead>Metric</TableHead>
          {series.map(item => <TableHead key={item.id}>{item.label}</TableHead>)}
        </TableRow></TableHeader>
        <TableBody>{axes.map(axis => <TableRow key={axis.key}>
          <TableHead scope="row">{axis.label}</TableHead>
          {series.map(item => <TableCell key={item.id} className="whitespace-normal">
            <RawMetric metric={item.metrics.get(axis.key)} />
          </TableCell>)}
        </TableRow>)}</TableBody>
      </Table>
    </CardContent>
  </Card>
}
