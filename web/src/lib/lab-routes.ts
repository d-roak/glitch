import { Activity, BarChart3, FlaskConical, ScrollText, Terminal } from "lucide-react"

export const labRoutes = [
  { href: "/studies", title: "Studies", icon: FlaskConical },
  { href: "/runs", title: "Runs", icon: Terminal },
  { href: "/ledger", title: "Ledger", icon: ScrollText },
  { href: "/compare", title: "Compare", icon: BarChart3 },
  { href: "/series-quality", title: "Series quality", icon: Activity },
] as const

export type LabRoute = typeof labRoutes[number]["href"]
