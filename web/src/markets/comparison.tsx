import { useMemo, useState } from "react"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { marketEndpoint, marketPath, readDepth, reader, validQuotes, type Pair, type Quotes } from "./api"
import { DepthChart } from "./depth"
import { LinePlot, type PlotLine } from "./line-plot"
import { bps, colors, latestQuote, number, quoteSpread, statusLabel, time } from "./model"
import { controlStyle, MarketLink, MarketPanel, MarketResult } from "./shared"
import { useMarket } from "./use-market"

const readQuotes = reader(validQuotes)
const maxVisible = 12

export function Comparison({ pair, navigate }: { pair: Pair; navigate: (href: string) => void }) {
  const [size, setSize] = useState("1000")
  const [window, setWindow] = useState("60")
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
        {[100, 1000, 10000, 100000].map(value => <option key={value} value={value}>{number(value)} {pair.quote}</option>)}
      </select>
      <select aria-label="Quote window" className={controlStyle} value={window} onChange={event => setWindow(event.target.value)}>
        <option value="60">Last minute</option><option value="300">Last 5 minutes</option><option value="900">Last 15 minutes</option>
      </select>
    </div>}>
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
  const lines = useMemo(() => stale ? [] : data.flatMap<PlotLine>(series => {
    if (!visible.includes(series.venue)) return []
    const color = colors[pair.venues.findIndex(item => item.id === series.venue) % colors.length] ?? colors[0]
    const samples = [...series.samples].sort((a, b) => a.source_time_ms - b.source_time_ms)
    return (["bid", "ask"] as const).map(side => ({
      key: `${series.venue}-${side}`, color, dashed: side === "bid",
      points: samples.map(sample => sample.status === "ok" && sample[side] !== null ? [sample.source_time_ms, sample[side]] : null),
    }))
  }), [pair, data, visible, stale])
  const ranked = visible.map(id => {
    const series = data.find(item => item.venue === id)
    const quote = latestQuote(series?.samples ?? [])
    return { id, series, quote, spread: stale ? null : quoteSpread(quote) }
  }).sort((a, b) => (a.spread ?? Infinity) - (b.spread ?? Infinity))
  const tightest = ranked[0]?.spread
  return <div className="grid min-w-0 gap-4 2xl:grid-cols-[minmax(0,3fr)_minmax(360px,2fr)]">
    <div className="min-w-0 space-y-2">
      <LinePlot label={`Bid and ask quotes in ${pair.quote}`} lines={lines}
        xLabel={value => time(value).slice(11, 19)} yLabel={value => new Intl.NumberFormat("en-US", { maximumFractionDigits: 6 }).format(value)} />
      <p className="text-xs text-muted-foreground">UTC · Price ({pair.quote}) · solid ask · dashed bid</p>
    </div>
    <Table aria-label="Ranked venue quotes">
      <TableHeader><TableRow><TableHead>Venue</TableHead><TableHead className="text-right">Spread</TableHead>
        <TableHead className="text-right">Bid</TableHead><TableHead className="text-right">Ask</TableHead></TableRow></TableHeader>
      <TableBody>{ranked.map(({ id, series, quote, spread }) => {
        const index = pair.venues.findIndex(venue => venue.id === id)
        const valid = quote?.status === "ok" && !stale
        return <TableRow key={id}>
          <TableCell>
            <div className="flex items-center gap-1">
              <span className="size-2 shrink-0 rounded-full" style={{ backgroundColor: colors[index % colors.length] }} aria-hidden />
              <MarketLink href={marketPath(pair.id, id)} navigate={navigate} variant="link" className="h-auto p-0 text-xs">{pair.venues[index].name}</MarketLink>
              {spread !== null && spread === tightest && <Badge variant="secondary">Tightest</Badge>}
            </div>
            <p className="text-xs text-muted-foreground">{stale ? "Stale" : statusLabel[quote?.status ?? "missing"]}{quote && ` · ${time(quote.source_time_ms)}`}</p>
            {series && <p className="text-xs text-muted-foreground">{series.fee_label}</p>}
          </TableCell>
          {[spread, valid ? quote.bid_bps : null, valid ? quote.ask_bps : null].map((value, i) =>
            <TableCell key={i} className="text-right font-mono text-xs">{bps(value)}</TableCell>)}
        </TableRow>
      })}</TableBody>
      <caption className="caption-bottom pt-2 text-left text-xs text-muted-foreground">Spread, bid and ask in basis points</caption>
    </Table>
  </div>
}
