import { statusLabel } from "@/lib/feed-format"
import { Badge } from "@/components/ui/badge"
import { Progress } from "@/components/ui/progress"

const accents: Record<string, string> = {
  complete: "border-emerald-500/30 bg-emerald-500/10 text-emerald-300",
  live: "border-emerald-500/30 bg-emerald-500/10 text-emerald-300",
  done: "border-emerald-500/30 bg-emerald-500/10 text-emerald-300",
  failed: "border-red-500/30 bg-red-500/10 text-red-300",
  stalled: "border-red-500/30 bg-red-500/10 text-red-300",
  syncing: "border-sky-500/30 bg-sky-500/10 text-sky-300",
  running: "border-sky-500/30 bg-sky-500/10 text-sky-300",
  lagging: "border-amber-500/30 bg-amber-500/10 text-amber-300",
  stale: "border-amber-500/30 bg-amber-500/10 text-amber-300",
  "retention-limited": "border-amber-500/30 bg-amber-500/10 text-amber-300",
}

export function StatusBadge({ state, children }: { state: string; children?: React.ReactNode }) {
  return <Badge variant="outline" className={accents[state]}>{children ?? statusLabel(state)}</Badge>
}

export function Meter({ label, value, caption }: { label: string; value: number | null; caption: string }) {
  return (
    <div className="grid min-w-25 gap-1.5">
      <span className="text-xs tabular-nums">{caption}</span>
      {value !== null && <Progress aria-label={label} value={value} />}
    </div>
  )
}
