import { statusLabel } from "@/lib/feed-format"
import { Badge } from "@/components/ui/badge"
import { Progress } from "@/components/ui/progress"

const accents: Record<string, string> = {
  complete: "border-positive/30 bg-positive/10 text-positive",
  live: "border-positive/30 bg-positive/10 text-positive",
  done: "border-positive/30 bg-positive/10 text-positive",
  failed: "border-destructive/30 bg-destructive/10 text-danger-text",
  stalled: "border-destructive/30 bg-destructive/10 text-danger-text",
  syncing: "border-info/30 bg-info/10 text-info",
  running: "border-info/30 bg-info/10 text-info",
  lagging: "border-caution/30 bg-caution/10 text-caution",
  stale: "border-caution/30 bg-caution/10 text-caution",
  "retention-limited": "border-caution/30 bg-caution/10 text-caution",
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
