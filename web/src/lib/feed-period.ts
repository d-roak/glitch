const dayMs = 86_400_000

function dateMillis(date: string): number | undefined {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) return
  const ms = Date.parse(`${date}T00:00:00Z`)
  if (Number.isFinite(ms) && new Date(ms).toISOString().slice(0, 10) === date) return ms
}

export function dateRange(from: string, to: string, earliest: string, today: string) {
  const start = dateMillis(from)
  const end = dateMillis(to)
  if (start === undefined || end === undefined || from < earliest || to > today || start > end) {
    throw new Error(`Choose a UTC date range from ${earliest} through ${today}.`)
  }
  return { start, end: end + dayMs }
}

export function formatPeriod(period: string) {
  return period.replace("..", " – ")
}
