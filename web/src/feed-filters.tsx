import { useId, useState } from "react"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import type { FeedSummary } from "@/lib/feeds-api"

interface FeedFilter<T> {
  label: string
  value: (row: T) => string
  format?: (value: string) => string
}

export function useFeedFilters<T extends FeedSummary>(rows: T[], status: FeedFilter<T>) {
  const id = useId()
  const [selected, setSelected] = useState<Record<string, string>>({})
  const filters: FeedFilter<T>[] = [
    { label: "Venue", value: (row: T) => row.feed.venue },
    { label: "Instrument", value: (row: T) => row.feed.instrument },
    { label: "Interval", value: (row: T) => `${row.feed.interval_minutes}m` },
    status,
  ]
  const filtered = rows.filter(row => filters.every(({ label, value }) =>
    selected[label] === undefined || value(row) === selected[label],
  ))

  const controls = (
    <div className="flex flex-wrap items-end gap-3">
      {filters.map(({ label, value, format }, index) => {
        const options = new Set(rows.map(value))
        const current = selected[label]
        if (current !== undefined) options.add(current)
        const triggerId = `${id}-${index}`
        return (
          <div className="grid gap-1.5 text-xs text-muted-foreground" key={label}>
            <label htmlFor={triggerId}>{label}</label>
            <Select value={current === undefined ? "all" : `value:${current}`} onValueChange={choice => {
              setSelected(previous => {
                const next = { ...previous }
                if (choice === "all") delete next[label]
                else next[label] = choice.slice("value:".length)
                return next
              })
            }}>
              <SelectTrigger id={triggerId} className="min-w-30 text-foreground"><SelectValue /></SelectTrigger>
              <SelectContent>
                <SelectItem value="all">All</SelectItem>
                {[...options].sort().map(option => (
                  <SelectItem key={option} value={`value:${option}`}>{format ? format(option) : option}</SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
        )
      })}
    </div>
  )
  return { filtered, controls }
}
