import type { Book, Candle, Level, Quote, VenueKind } from "./api.ts"

const decimal = new Intl.NumberFormat("en-US", { maximumFractionDigits: 10 })
export const number = (value: number | null | undefined) => value == null ? "—" : decimal.format(value)
export const bps = (value: number | null | undefined) => value == null ? "—" : value.toFixed(2)
export const time = (value: number) => new Date(value).toISOString().replace("T", " ").slice(0, 19) + " UTC"
export const colors = ["#52d6be", "#f7ab69", "#a9a0ff", "#f88bb8", "#72c5fa", "#d0d977", "#ff8c84", "#a6db98", "#e7d4a0", "#ee94ec", "#b6cadd", "#cf9c84"]

export const venueKinds: Record<VenueKind, string> = { clob: "Order book", amm: "AMM", pamm: "pAMM" }
export const statusLabel = { ok: "Available", stale: "Stale", missing: "Missing", not_supported: "Not supported" }

function groupedLevels(levels: Level[], step: number | null, bid: boolean) {
  const bins = new Map<number, number>()
  for (const { price, size } of levels) {
    const ratio = step ? price / step : price
    const tick = Math.abs(ratio - Math.round(ratio)) <= Math.abs(ratio) * Number.EPSILON * 2 ? Math.round(ratio) : ratio
    const grouped = step ? Number(((bid ? Math.floor(tick) : Math.ceil(tick)) * step).toPrecision(15)) : price
    bins.set(grouped, (bins.get(grouped) ?? 0) + size)
  }
  let cumulative = 0
  return [...bins].sort(([a], [b]) => bid ? b - a : a - b).map(([price, size]) => {
    cumulative += size
    return { price, size, cumulative }
  })
}

export function summarizeBook(book: Book, step: number | null) {
  const rawBids = groupedLevels(book.bids, null, true)
  const rawAsks = groupedLevels(book.asks, null, false)
  const bid = rawBids[0]?.price
  const ask = rawAsks[0]?.price
  const bidSize = rawBids.at(-1)?.cumulative ?? 0
  const askSize = rawAsks.at(-1)?.cumulative ?? 0
  return {
    bids: step ? groupedLevels(book.bids, step, true) : rawBids,
    asks: step ? groupedLevels(book.asks, step, false) : rawAsks,
    mid: bid !== undefined && ask !== undefined && ask >= bid ? (bid + ask) / 2 : null,
    imbalance: bidSize > 0 && askSize > 0 ? bidSize / (bidSize + askSize) : null,
  }
}

export function rollingAverage(candles: Candle[], period: number, intervalMs: number) {
  return candles.map((candle, index) => {
    if (index + 1 < period) return null
    const window = candles.slice(index + 1 - period, index + 1)
    if (window.some((point, i) => point.open_time_ms !== candle.open_time_ms - (period - 1 - i) * intervalMs)) return null
    return window.reduce((sum, point) => sum + point.close, 0) / period
  })
}

export function latestQuote(quotes: Quote[]) {
  return quotes.reduce<Quote | undefined>((latest, item) =>
    !latest || item.source_time_ms >= latest.source_time_ms ? item : latest, undefined)
}

export function quoteSpread(quote: Quote | undefined) {
  return quote?.status === "ok" && quote.bid_bps !== null && quote.ask_bps !== null
    ? quote.ask_bps - quote.bid_bps : null
}

// Limit SVG work per series. Preserve extrema and explicit gaps in each bucket.
export function limitPlot(points: (readonly [number, number] | null)[], buckets = 240) {
  if (points.length <= buckets * 2) return points
  const result: typeof points = []
  const stride = Math.ceil(points.length / buckets)
  for (let start = 0; start < points.length; start += stride) {
    let min = start, max = start
    const end = Math.min(points.length, start + stride)
    for (let i = start; i < end; i++) {
      const point = points[i]
      if (!point) { min = -1; break }
      if (point[1] < points[min]![1]) min = i
      if (point[1] > points[max]![1]) max = i
    }
    if (min === -1) result.push(null)
    else if (min === max) result.push(points[min])
    else result.push(points[Math.min(min, max)], points[Math.max(min, max)])
  }
  return result
}
