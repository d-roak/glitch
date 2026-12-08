import type { ReactNode } from "react"

import { Badge } from "@/components/ui/badge"
import { cn } from "@/lib/utils"
const tones = {
  neutral: "text-muted-foreground",
  healthy: "text-emerald-400",
  attention: "text-amber-400",
  problem: "text-destructive",
}

export function StateBadge({ children, tone = "neutral" }: { children: ReactNode; tone?: keyof typeof tones }) {
  return (
    <Badge variant="outline" className={cn("gap-1.5 bg-muted/40", tones[tone])}>
      <span className="size-1.5 rounded-full bg-current" aria-hidden="true" />
      {children}
    </Badge>
  )
}
