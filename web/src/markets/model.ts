import type { Candle, Level, Quote, VenueKind } from "./api.ts"

const decimal = new Intl.NumberFormat("en-US", { maximumFractionDigits: 10 })
export const number = (value: number | null | undefined) => value == null ? "—" : decimal.format(value)
export const bps = (value: number | null | undefined) => value == null ? "—" : value.toFixed(2)
export const time = (value: number) => new Date(value).toISOString().replace("T", " ").slice(0, 19) + " UTC"
const chartColors = ["--chart-1", "--chart-2", "--chart-3", "--chart-4", "--chart-5", "--muted-foreground"]
export const colors = [
  ...chartColors.map(color => `var(${color})`),
  ...chartColors.map(color => `color-mix(in srgb, var(${color}) 58%, white)`),
]

export const venueKinds: Record<VenueKind, string> = { clob: "Order book", amm: "AMM", pamm: "pAMM" }
export const statusLabel = { ok: "Available", stale: "Stale", missing: "Missing", not_supported: "Not supported", insufficient_depth: "Insufficient depth" }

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

export function groupBook(book: { bids: Level[]; asks: Level[] }, step: number | null) {
  return { bids: groupedLevels(book.bids, step, true), asks: groupedLevels(book.asks, step, false) }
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
    !latest || item.sample_time_ms >= latest.sample_time_ms ? item : latest, undefined)
}

// Limit SVG work per series. Preserve extrema and explicit gaps in each bucket.
export function limitPlot(points: (readonly [number, number] | null)[], buckets = 240) {
  if (points.length <= buckets * 2) return points
  const result: typeof points = []
  const stride = Math.ceil(points.length / buckets)
  for (let start = 0; start < points.length; start += stride) {
    const end = Math.min(points.length, start + stride)
    type Extreme = [index: number, point: NonNullable<typeof points[number]>]
    let min: Extreme | undefined
    let max: Extreme | undefined
    function flush() {
      if (!min || !max) return
      if (min[0] === max[0]) result.push(min[1])
      else if (min[0] < max[0]) result.push(min[1], max[1])
      else result.push(max[1], min[1])
      min = max = undefined
    }
    for (let i = start; i < end; i++) {
      const point = points[i]
      if (!point) {
        flush()
        if (result.at(-1) !== null) result.push(null)
      } else {
        if (!min || point[1] < min[1][1]) min = [i, point]
        if (!max || point[1] > max[1][1]) max = [i, point]
      }
    }
    flush()
  }
  return result
}
