import type { Fraction, Job } from "./feeds-api.ts"

export function coveragePercent(fraction?: Fraction | null): number | null {
  if (!fraction) {
    return null
  }
  const { numerator, denominator } = fraction
  if (!Number.isSafeInteger(numerator) || !Number.isSafeInteger(denominator)
      || numerator < 0 || denominator <= 0 || numerator > denominator) {
    return null
  }
  return 100 * numerator / denominator
}

export function formatCoverage(fraction?: Fraction | null): string {
  const percent = coveragePercent(fraction)
  if (percent === null) return "Unavailable"
  if (percent > 0 && percent < 0.1) return "<0.1%"
  if (percent < 100 && percent > 99.9) return ">99.9%"
  return `${Number(percent.toFixed(1))}%`
}

function measured(value: number | null | undefined): value is number {
  return typeof value === "number" && Number.isFinite(value) && value >= 0
}

export function formatLatency(ms?: number | null): string {
  if (!measured(ms)) return "Unavailable"
  return ms < 1000 ? `${ms} ms` : `${Number((ms / 1000).toFixed(2))} s`
}

export function formatAge(seconds?: number | null): string {
  if (!measured(seconds)) return "Unavailable"
  const total = Math.floor(seconds)
  const days = Math.floor(total / 86400)
  const hours = Math.floor(total / 3600) % 24
  const minutes = Math.floor(total / 60) % 60
  if (days) return `${days}d ${hours}h ago`
  if (hours) return `${hours}h ${minutes}m ago`
  if (minutes) return `${minutes}m ${total % 60}s ago`
  return `${total}s ago`
}

export function formatUtc(ms?: number | null): string {
  if (!measured(ms) || ms > 8.64e15) return "Unavailable"
  return new Date(ms).toISOString().replace("T", " ").replace(/\.\d{3}Z$/, " UTC")
}

export function isActiveJob(job: Job): boolean {
  return job.state === "queued" || job.state === "running"
}

const labels: Record<string, string> = {
  complete: "Completed", empty: "Not synced", "no-fetcher": "No fetcher",
  "retention-limited": "Retention-limited", not_following: "Not following",
  "not-following": "Not following", "not following": "Not following", n_a: "N/A", "n/a": "N/A", na: "N/A", done: "Completed",
}

export function statusLabel(status: string) {
  return labels[status] ?? status.charAt(0).toUpperCase() + status.slice(1)
}
