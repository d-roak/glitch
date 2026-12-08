import type { FeedStatus } from "./feed-types.ts"

export const coverageLabels: Record<FeedStatus, string> = {
  complete: "completed", partial: "partial", empty: "not synced",
  syncing: "syncing", failed: "failed", "no-fetcher": "no fetcher",
}

export type CoveragePeriod =
  | { kind: "month"; value: string }
  | { kind: "from-to"; from: string; to: string }
  | { kind: "30d" | "ytd" | "all" }

export function currentMonth(now = Date.now()) {
  return new Date(now).toISOString().slice(0, 7)
}

export function formatPeriod(period: CoveragePeriod | string): string {
  if (typeof period !== "string") {
    if (period.kind === "month") return period.value
    if (period.kind === "from-to") return `${period.from} – ${period.to}`
    return formatPeriod(period.kind)
  }
  switch (period) {
    case "30d": return "Last 30 days"
    case "ytd": return "Year to date"
    case "all": return "Since inception"
    default: return period
  }
}

export function periodKey(period: CoveragePeriod): string {
  if (period.kind === "month") return period.value
  if (period.kind === "from-to") return `${period.from}..${period.to}`
  return period.kind
}

export function coveragePercent(covered?: number | null, expected?: number | null) {
  if (covered == null || expected == null || covered < 0 || expected <= 0 || covered > expected) {
    return null
  }
  return Math.floor(100 * (covered / expected))
}

export function formatAge(seconds?: number | null) {
  if (seconds == null || seconds < 0) return "—"
  if (seconds < 60) return `${seconds} s`
  if (seconds < 3600) return `${Math.floor(seconds / 60)} min`
  if (seconds < 86400) return `${Math.floor(seconds / 3600)} h ${Math.floor(seconds % 3600 / 60)} min`
  return `${Math.floor(seconds / 86400)} d ${Math.floor(seconds % 86400 / 3600)} h`
}

export function formatLatency(ms?: number | null) {
  return ms == null || ms < 0 ? "—" : `${ms} ms`
}

export function formatUtc(ms?: number | null) {
  if (ms == null) return "—"
  const date = new Date(ms)
  return Number.isNaN(date.valueOf()) ? "—" : date.toISOString().slice(0, 19).replace("T", " ") + " UTC"
}
