import { useMemo, useState } from "react"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { marketEndpoint, marketPath, readDepth, readQuotes, type Pair, type Quotes } from "./api"
import { DepthChart } from "./depth"
import { LinePlot, type PlotLine } from "./line-plot"
import { bps, colors, latestQuote, number, statusLabel, time } from "./model"
import { controlStyle, MarketLink, MarketPanel, MarketResult } from "./shared"
import { useMarket } from "./use-market"

const maxVisible = 12

export function Comparison({ pair, assumption, navigate }: { pair: Pair; assumption: string | null; navigate: (href: string) => void }) {
  const [size, setSize] = useState("0.1")
  const [window, setWindow] = useState("15m")
  const [selection, setSelection] = useState<string[]>(() => pair.venues.slice(0, 6).map(venue => venue.id))
  const visible = useMemo(() => pair.venues.filter(venue => selection.includes(venue.id)).map(venue => venue.id), [pair, selection])
  const base = marketEndpoint(pair.id)
  const quotes = useMarket(`${base}/quotes?size=${size}&window=${window}`, readQuotes)
  const depth = useMarket(`${base}/depth`, readDepth)
  return <>
    <fieldset className="min-w-0 rounded-lg border px-3 pb-3">
      <legend className="px-1 text-sm font-medium">Venues</legend>
      <div className="flex max-h-36 flex-wrap gap-2 overflow-y-auto pt-1">
        {pair.venues.map((venue, i) => <Button key={venue.id} size="sm" variant={visible.includes(venue.id) ? "secondary" : "outline"}
          aria-pressed={visible.includes(venue.id)} disabled={visible.length >= maxVisible && !visible.includes(venue.id)}
          onClick={() => setSelection(visible.includes(venue.id) ? visible.filter(id => id !== venue.id) : [...visible, venue.id])}>
          <span className="size-2 rounded-full" style={{ backgroundColor: colors[i % colors.length] }} aria-hidden />{venue.name}
        </Button>)}
      </div>
      {pair.venues.length > maxVisible && <p className="mt-2 text-xs text-muted-foreground">Show up to {maxVisible} venues at a time.</p>}
    </fieldset>
    <MarketPanel title="Quotes over time" actions={<div className="flex flex-wrap gap-2">
      <select aria-label="Quote size" className={controlStyle} value={size} onChange={event => setSize(event.target.value)}>
        {[0.01, 0.1, 1, 10, 100].map(value => <option key={value} value={value}>{number(value)} {pair.base}</option>)}
      </select>
      <select aria-label="Quote window" className={controlStyle} value={window} onChange={event => setWindow(event.target.value)}>
        {["5m", "15m", "1h", "4h", "24h"].map(window => <option key={window} value={window}>Last {window}</option>)}
      </select>
    </div>}>
      {assumption && <p className="text-xs text-muted-foreground">{assumption}</p>}
      <MarketResult result={quotes}>{(data, stale) => <QuoteChart pair={pair} data={data} visible={visible} stale={stale} navigate={navigate} />}</MarketResult>
    </MarketPanel>
    <MarketPanel title="Cumulative depth">
      <MarketResult result={depth}>{(data, stale) => <DepthChart data={data} pair={pair} visible={visible} stale={stale} />}</MarketResult>
    </MarketPanel>
  </>
}

function QuoteChart({ pair, data, visible, stale, navigate }: {
  pair: Pair; data: Quotes; visible: string[]; stale: boolean; navigate: (href: string) => void
}) {
  const lines = useMemo(() => stale ? [] : data.venues.flatMap<PlotLine>(series => {
    if (!visible.includes(series.venue)) return []
    const color = colors[pair.venues.findIndex(item => item.id === series.venue) % colors.length] ?? colors[0]
    const samples = [...series.samples].sort((a, b) => a.sample_time_ms - b.sample_time_ms)
    return (["bid", "ask"] as const).map(side => ({
      key: `${series.venue}-${side}`, color, dashed: side === "bid",
      points: samples.map(sample => sample[side].price === null ? null : [sample.sample_time_ms, sample[side].price]),
    }))
  }), [pair, data, visible, stale])
  const ranked = visible.map(id => {
    const series = data.venues.find(item => item.venue === id)
    const quote = latestQuote(series?.samples.filter(sample => !data.captured || sample.source_time_ms != null) ?? [])
    const entry = stale || data.reference.status !== "ok" ? undefined : data.ranking.find(item => item.venue === id)
    return { id, series, quote, entry }
  }).sort((a, b) => (a.entry?.spread_bps ?? Infinity) - (b.entry?.spread_bps ?? Infinity))
  const tightest = ranked.filter(row => row.entry).length > 1 ? ranked[0]?.entry?.spread_bps : undefined
  return <div className="grid min-w-0 gap-4 2xl:grid-cols-[minmax(0,3fr)_minmax(360px,2fr)]">
    <div className="min-w-0 space-y-2">
      {data.captured && <p className="text-xs text-muted-foreground">Window ending at the newest captured block. Ranking requires fresh quotes from that block.</p>}
      <LinePlot label={`Bid and ask quotes in ${pair.quote}`} lines={lines}
        xLabel={value => time(value).slice(11, 16)} yLabel={value => new Intl.NumberFormat("en-US", { maximumFractionDigits: 6 }).format(value)} />
      <p className="text-xs text-muted-foreground">UTC · Price ({pair.quote}) · solid ask · dashed bid</p>
    </div>
    <Table aria-label="Ranked venue quotes">
      <TableHeader><TableRow><TableHead>Venue</TableHead><TableHead className="text-right">Spread</TableHead>
        <TableHead className="text-right">Bid</TableHead><TableHead className="text-right">Ask</TableHead></TableRow></TableHeader>
      <TableBody>{ranked.map(({ id, series, quote, entry }) => {
        const index = pair.venues.findIndex(venue => venue.id === id)
        const source = entry?.source_time_ms ?? quote?.source_time_ms
        const bidStatus = statusLabel[quote?.bid.status ?? "missing"]
        const askStatus = statusLabel[quote?.ask.status ?? "missing"]
        const captureStatus = data.captured ? series?.status ?? data.reference.status : null
        const freshness = stale || captureStatus === "stale" ? "Stale"
          : bidStatus === askStatus ? bidStatus : `Bid ${bidStatus} · ask ${askStatus}`
        return <TableRow key={id}>
          <TableCell>
            <div className="flex items-center gap-1">
              <span className="size-2 shrink-0 rounded-full" style={{ backgroundColor: colors[index % colors.length] }} aria-hidden />
              <MarketLink href={marketPath(pair.id, id)} navigate={navigate} variant="link" className="h-auto p-0 text-xs">{pair.venues[index].name}</MarketLink>
              {entry && entry.spread_bps === tightest && <Badge variant="secondary">Tightest</Badge>}
            </div>
            <p className="text-xs text-muted-foreground">{freshness}{source != null && ` · ${time(source)}`}</p>
            {series && <p className="text-xs text-muted-foreground">{series.fee_label}</p>}
          </TableCell>
          {[entry?.spread_bps, entry?.bid_bps, entry?.ask_bps].map((value, i) =>
            <TableCell key={i} className="text-right font-mono text-xs">{bps(value)}</TableCell>)}
        </TableRow>
      })}</TableBody>
      <caption className="caption-bottom pt-2 text-left text-xs text-muted-foreground">Spread, bid and ask in bps · reference {number(data.reference.price)} {pair.quote} · {data.reference.venue} · {time(data.reference.source_time_ms)} · {statusLabel[data.reference.status]}</caption>
    </Table>
  </div>
}
