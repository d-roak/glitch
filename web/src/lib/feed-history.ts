import type { FeedDetail } from "./feeds-api.ts"

type HistoryPoint = NonNullable<FeedDetail["history"]>[number]

export function freshnessPlot(history: readonly HistoryPoint[]): HistoryPoint[] {
  const plot: HistoryPoint[] = []
  let previous: HistoryPoint | undefined
  for (const point of history) {
    if (previous && point.ingest_latency_ms !== null && point.at_ms - previous.at_ms > 1) {
      // The old bucket keeps aging until this retrieval makes the newer one available.
      // Separate the two timestamps so the chart tooltip can resolve either point.
      const before = point.at_ms - 1
      const previousAgeMs = previous.ingest_latency_ms ?? previous.data_age_seconds * 1000
      plot.push({
        at_ms: before,
        data_age_seconds: Math.floor((previousAgeMs + before - previous.at_ms) / 1000),
        ingest_latency_ms: null,
      })
    }
    plot.push(point)
    previous = point
  }
  return plot
}

const compactTick = new Intl.NumberFormat("en", { notation: "compact", maximumFractionDigits: 1 })

export function formatHistoryTick(value: number) {
  return compactTick.format(value)
}
