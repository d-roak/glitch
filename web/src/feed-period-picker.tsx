import { useState } from "react"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import type { FeedList } from "@/lib/feeds-api"
import { dateRange } from "@/lib/feed-period"

export function FeedPeriodPicker({ period, rangeStart, rangeEnd, presets, setPeriod }: Pick<FeedList, "rangeStart" | "rangeEnd" | "presets"> & {
  period: string
  setPeriod: (period: string) => void
}) {
  const [initialFrom, initialTo] = period.split("..")
  const [from, setFrom] = useState(initialTo ? initialFrom : "")
  const [to, setTo] = useState(initialTo ?? "")
  const [error, setError] = useState("")
  const [browserToday] = useState(() => new Date().toISOString().slice(0, 10))
  const today = rangeEnd ?? browserToday
  const month = today.slice(0, 7)
  return (
    <div className="grid gap-3">
      <label className="grid w-fit gap-1.5 text-xs text-muted-foreground">
        Archive month (UTC)
        <Input className="w-40 text-foreground" type="month" value={initialTo ? "" : period} min="1970-01" max={month}
          onChange={event => {
            if (event.target.validity.valid && /^\d{4}-\d{2}$/.test(event.target.value)) setPeriod(event.target.value)
          }} />
      </label>
      {rangeStart && rangeEnd && rangeStart <= rangeEnd && (
        <form className="grid gap-2" onSubmit={event => {
          event.preventDefault()
          try {
            dateRange(from, to, rangeStart, today)
            setError("")
            setPeriod(`${from}..${to}`)
          } catch (error) {
            setError(error instanceof Error ? error.message : String(error))
          }
        }}>
          <div className="flex flex-wrap gap-2" aria-label="Archive date presets">
            {presets.map(preset => (
              <Button key={preset.label} size="sm" type="button" variant="outline"
                aria-pressed={period === `${preset.from}..${today}`}
                onClick={() => { setFrom(preset.from); setTo(today); setError(""); setPeriod(`${preset.from}..${today}`) }}>{preset.label}</Button>
            ))}
          </div>
          <div className="flex flex-wrap items-end gap-2">
            <label className="grid gap-1.5 text-xs text-muted-foreground">From (UTC)
              <Input type="date" min={rangeStart} max={to || today} value={from} required onChange={event => setFrom(event.target.value)} />
            </label>
            <label className="grid gap-1.5 text-xs text-muted-foreground">To (UTC, inclusive)
              <Input type="date" min={from || rangeStart} max={today} value={to} required onChange={event => setTo(event.target.value)} />
            </label>
            <Button type="submit" variant="outline">Apply range</Button>
          </div>
          {error && <p role="alert" className="text-sm text-destructive">{error}</p>}
        </form>
      )}
    </div>
  )
}
