import { lazy, Suspense, useEffect, useMemo, useState } from "react"
import { Button } from "@/components/ui/button"
import { Skeleton } from "@/components/ui/skeleton"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import {
  marketEndpoint, readBook, readCandles, readDepth, readLadder, readStats, readTrades,
  type Book, type Interval, type Ladder, type Pair, type Stats, type Venue,
} from "./api"
import { groupBook, number, statusLabel, time } from "./model"
import { controlStyle, MarketPanel, MarketResult } from "./shared"
import { DepthChart } from "./depth"
import { useMarket } from "./use-market"

const CandleChart = lazy(() => import("./candle-chart"))
const intervals: Interval[] = ["5m", "15m", "1h", "4h"]
function Countdown({ at }: { at: number }) {
  const [now, setNow] = useState(Date.now)
  useEffect(() => {
    const interval = setInterval(() => setNow(Date.now()), 1000)
    return () => clearInterval(interval)
  }, [])
  const seconds = Math.ceil((at - now) / 1000)
  if (seconds <= 0) return "Awaiting update"
  return [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60]
    .map(value => String(value).padStart(2, "0")).join(":")
}

const fields: [keyof Stats, string][] = [
  ["mark", "Mark"], ["oracle", "Oracle"], ["volume_24h", "24h volume"], ["open_interest", "Open interest"],
  ["funding", "Funding"], ["funding_countdown", "Next funding"],
]

export function VenueMarket({ pair, venue }: { pair: Pair; venue: Venue }) {
  const endpoint = marketEndpoint(pair.id, venue.id)
  const [interval, setIntervalValue] = useState<Interval>("5m")
  const [averages, setAverages] = useState(false)
  const stats = useMarket(`${endpoint}/stats`, readStats)
  const candles = useMarket(`${endpoint}/candles?interval=${interval}`, readCandles, 15000)
  return <>
    <MarketPanel title="Market stats">
      <MarketResult result={stats}>{data =>
        <dl className="grid grid-cols-2 gap-3 md:grid-cols-3 2xl:grid-cols-6">
          {fields.map(([key, label]) => {
            const item = data[key]
            return <div key={key} className="min-w-0 rounded-md border p-2.5">
              <dt className="text-xs text-muted-foreground">{label}</dt>
              <dd className="break-all font-mono text-lg tabular-nums">
                {item.value === null ? statusLabel[item.status] : key === "funding_countdown"
                  ? item.status === "stale" ? "Stale" : <Countdown at={item.value} />
                  : item.unit === "fraction_per_hour" ? `${number(item.value * 100)}%/h` : `${number(item.value)} ${item.unit}`}
              </dd>
              {item.source_time_ms !== null && <dd className="text-[11px] text-muted-foreground">
                {item.status === "stale" && "Stale · "}{time(item.source_time_ms)}
              </dd>}
            </div>
          })}
        </dl>}
      </MarketResult>
    </MarketPanel>
    <div className="grid min-w-0 items-start gap-4 xl:grid-cols-[minmax(0,2fr)_minmax(300px,1fr)]">
      <MarketPanel title={`${pair.label} candles`} actions={<div className="flex flex-wrap gap-1">
        {intervals.map(value => <Button key={value} size="sm" variant={interval === value ? "secondary" : "ghost"}
          aria-pressed={interval === value} onClick={() => setIntervalValue(value)}>{value}</Button>)}
        <Button size="sm" variant={averages ? "secondary" : "outline"} aria-pressed={averages} onClick={() => setAverages(!averages)}>SMA</Button>
      </div>}>
        <MarketResult result={candles}>{data => data.length ?
          <Suspense fallback={<Skeleton className="h-[335px] w-full" />}><CandleChart key={interval} candles={data} interval={interval} averages={averages} /></Suspense>
          : <p className="text-sm text-muted-foreground">No candles for this interval.</p>}</MarketResult>
      </MarketPanel>
      <VenueLiquidity pair={pair} venue={venue} endpoint={endpoint} />
    </div>
  </>
}

function VenueLiquidity({ pair, venue, endpoint }: { pair: Pair; venue: Venue; endpoint: string }) {
  const [showTrades, setShowTrades] = useState(false)
  const book = useMarket(!showTrades && venue.kind === "clob" ? `${endpoint}/book` : null, readBook)
  // Pool quotes come from the venue's liquidity endpoint at executable request sizes.
  const ladder = useMarket(!showTrades && venue.kind !== "clob" ? `${endpoint}/book` : null, readLadder)
  const trades = useMarket(showTrades ? `${endpoint}/trades` : null, readTrades)
  const liquidity = venue.kind === "clob" ? "Order book" : "Quote ladder"
  return <MarketPanel title={showTrades ? "Recent trades" : liquidity} actions={<div className="flex flex-wrap gap-1">
    <Button size="sm" variant={showTrades ? "ghost" : "secondary"} aria-pressed={!showTrades} onClick={() => setShowTrades(false)}>{liquidity}</Button>
    <Button size="sm" variant={showTrades ? "secondary" : "ghost"} aria-pressed={showTrades} onClick={() => setShowTrades(true)}>Trades</Button>
  </div>}>
    {showTrades ? <MarketResult result={trades}>{data => <>
      {venue.kind !== "clob" && <p className="text-xs text-muted-foreground">
        {venue.kind === "pamm" ? "Swap events from one observed block." : "Swap events from sampled blocks. Coverage can have gaps."}
      </p>}
      {data.length ? <Table aria-label="Recent trades">
        <TableHeader><TableRow><TableHead>Source (UTC)</TableHead><TableHead>Side</TableHead><TableHead>Price ({pair.quote})</TableHead><TableHead>Size ({pair.base})</TableHead></TableRow></TableHeader>
        <TableBody>{data.slice(-40).reverse().map(trade =>
          <TableRow key={trade.id} className="font-mono text-xs"><TableCell>{time(trade.source_time_ms).slice(0, 19)}</TableCell>
            <TableCell>{trade.side}</TableCell><TableCell>{number(trade.price)}</TableCell><TableCell>{number(trade.size)}</TableCell></TableRow>)}</TableBody>
      </Table> : <p className="text-sm text-muted-foreground">No recent trades.</p>}
    </>}</MarketResult>
      : venue.kind === "clob" ? <MarketResult result={book}>{data => <OrderBook book={data} base={pair.base} />}</MarketResult>
      : <>
        <MarketResult result={ladder}>{data => <PoolLadder data={data} pair={pair} />}</MarketResult>
        <PoolDepth pair={pair} venue={venue} />
      </>}
  </MarketPanel>
}

function PoolLadder({ data, pair }: { data: Ladder; pair: Pair }) {
  const showGas = data.quotes.some(level => level.gasUnits !== null)
  return <>
    {data.reserves && <dl className="flex flex-wrap gap-x-6 gap-y-2 text-xs" aria-label="Constant-product reserves">
      <div><dt className="text-muted-foreground">{pair.base} reserve</dt>
        <dd className="font-mono">{number(data.reserves.base)} {pair.base}</dd></div>
      <div><dt className="text-muted-foreground">{pair.quote} reserve</dt>
        <dd className="font-mono">{number(data.reserves.quote)} {pair.quote}</dd></div>
    </dl>}
    {data.block && <p className="text-xs text-muted-foreground">Block {data.block}</p>}
    {data.feeLabel && <p className="text-xs text-muted-foreground">{data.feeLabel}</p>}
    {data.reserves && <p className="text-xs text-muted-foreground">Average swap prices at each size, including the pool fee.</p>}
    {data.quotes.length ? <Table aria-label="Pool quote ladder">
      <TableHeader><TableRow><TableHead>Size ({pair.base})</TableHead><TableHead>Bid ({pair.quote}/{pair.base})</TableHead><TableHead>Ask ({pair.quote}/{pair.base})</TableHead><TableHead>Source (UTC)</TableHead>
        {showGas && <TableHead>Quoter gas units</TableHead>}
      </TableRow></TableHeader>
      <TableBody>{[...data.quotes].sort((a, b) => Number(a.size) - Number(b.size)).map((level, i) =>
        <TableRow key={i} className="font-mono text-xs">
          <TableCell>{level.size}</TableCell><TableCell>{level.bid.price === null ? statusLabel[level.bid.status] : number(level.bid.price)}</TableCell>
          <TableCell>{level.ask.price === null ? statusLabel[level.ask.status] : number(level.ask.price)}</TableCell>
          <TableCell>{time(level.source_time_ms).slice(0, 19)}</TableCell>
          {showGas && <TableCell>{level.gasUnits ?? "Missing"}</TableCell>}
        </TableRow>)}</TableBody>
    </Table> : <p className="text-sm text-muted-foreground">No pool quotes.</p>}
    {data.failures.length > 0 && <details>
      <summary className="text-sm">Failed quote requests ({data.failures.length})</summary>
      <Table aria-label="Failed pool quotes">
        <TableHeader><TableRow><TableHead>Input token</TableHead><TableHead>Atomic input</TableHead><TableHead>Reason</TableHead><TableHead>Source (UTC)</TableHead></TableRow></TableHeader>
        <TableBody>{data.failures.map((failure, i) => <TableRow key={i} className="font-mono text-xs">
          <TableCell>{failure.tokenIn}</TableCell><TableCell>{failure.amountInAtomic}</TableCell>
          <TableCell>{failure.reason.replaceAll("_", " ")}</TableCell><TableCell>{time(failure.source_time_ms).slice(0, 19)}</TableCell>
        </TableRow>)}</TableBody>
      </Table>
    </details>}
  </>
}

function PoolDepth({ pair, venue }: { pair: Pair; venue: Venue }) {
  const depth = useMarket(`${marketEndpoint(pair.id)}/depth`, readDepth)
  return <div className="space-y-2 border-t pt-3">
    <h3 className="text-sm font-medium">Pool depth</h3>
    <MarketResult result={depth}>{(data, stale) => <DepthChart data={data} pair={pair} visible={[venue.id]} stale={stale} />}</MarketResult>
  </div>
}

function OrderBook({ book, base }: { book: Book; base: string }) {
  const [group, setGroup] = useState("raw")
  const { bids, asks } = useMemo(() => groupBook(book, group === "raw" ? null : Number(group)), [book, group])
  const bidShare = (book.imbalance + 1) / 2
  const shownBids = bids.slice(0, 12)
  const shownAsks = asks.slice(0, 12)
  const max = Math.max(shownBids.at(-1)?.cumulative ?? 0, shownAsks.at(-1)?.cumulative ?? 0)
  function rows(levels: typeof bids, side: "bid" | "ask") {
    return levels.map(level => <TableRow key={level.price} className="font-mono text-xs"
      style={{ backgroundImage: `linear-gradient(to left, ${side === "bid" ? "color-mix(in srgb, var(--primary) 14%, transparent)" : "color-mix(in srgb, var(--destructive) 14%, transparent)"} ${level.cumulative / max * 100}%, transparent 0)` }}>
      <TableCell className={side === "bid" ? "text-positive" : "text-danger-text"}>{number(level.price)}</TableCell>
      <TableCell className="text-right">{number(level.size)}</TableCell><TableCell className="text-right">{number(level.cumulative)}</TableCell>
    </TableRow>)
  }
  return <div className="space-y-2">
    <label className="flex items-center justify-between gap-2 text-xs text-muted-foreground">Price grouping
      <select className={controlStyle} value={group} onChange={event => setGroup(event.target.value)}>
        <option value="raw">Raw levels</option>{["0.01", "0.1", "1", "10", "100"].map(step => <option key={step}>{step}</option>)}
      </select>
    </label>
    {!max ? <p className="text-sm text-muted-foreground">No book levels.</p> : <Table aria-label="Order book levels">
      <TableHeader><TableRow><TableHead>Price</TableHead><TableHead className="text-right">Size ({base})</TableHead><TableHead className="text-right">Total ({base})</TableHead></TableRow></TableHeader>
      <TableBody>
        {rows([...shownAsks].reverse(), "ask")}
        <TableRow className="bg-muted"><TableCell colSpan={3} className="text-center font-mono tabular-nums">Mid {number(book.mid)}</TableCell></TableRow>
        {rows(shownBids, "bid")}
      </TableBody>
    </Table>}
    <p className="flex justify-between text-xs text-muted-foreground"><span>Bid / ask size</span><span>{`${(bidShare * 100).toFixed(1)}% / ${((1 - bidShare) * 100).toFixed(1)}%`}</span></p>
    <div className="h-1 overflow-hidden rounded-full bg-destructive/60" aria-hidden>
      <div className="h-full bg-positive" style={{ width: `${bidShare * 100}%` }} />
    </div>
  </div>
}
