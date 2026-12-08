import { useState } from "react"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { archivePresets, dateRange } from "@/lib/feed-period"

export function FeedPeriodPicker({ period, rangeStart, setPeriod }: {
  period: string
  rangeStart: string | null
  setPeriod: (period: string) => void
}) {
  const [now] = useState(Date.now)
  const [initialFrom, initialTo] = period.split("..")
  const [from, setFrom] = useState(initialTo ? initialFrom : "")
  const [to, setTo] = useState(initialTo ?? "")
  const [error, setError] = useState("")
  const { today, presets } = archivePresets(now, rangeStart ?? "")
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
      {rangeStart && (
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
          <div className="flex flex-wrap gap-2" aria-label="Demo date presets">
            {presets.map(preset => (
              <Button key={preset.label} size="sm" type="button" variant="outline"
                aria-pressed={period === `${preset.from}..${today}`}
                onClick={() => setPeriod(`${preset.from}..${today}`)}>{preset.label}</Button>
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
