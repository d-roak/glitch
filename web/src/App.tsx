import { useEffect, useState } from "react"
import { AlertCircleIcon, BookOpenIcon, DatabaseIcon, FlaskConicalIcon, HistoryIcon, ListChecksIcon } from "lucide-react"

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Separator } from "@/components/ui/separator"
import {
  Sidebar, SidebarContent, SidebarGroup, SidebarGroupContent, SidebarGroupLabel, SidebarHeader,
  SidebarInset, SidebarMenu, SidebarMenuButton, SidebarMenuItem, SidebarProvider, SidebarTrigger,
} from "@/components/ui/sidebar"
import { Skeleton } from "@/components/ui/skeleton"
import { TooltipProvider } from "@/components/ui/tooltip"
import { FeedsPage } from "@/components/feeds-page"
import { createFeedClient } from "@/lib/feed-api"
import type { CoveragePeriod } from "@/lib/feed-format"
import { jobActive } from "@/lib/feed-types"
import type { Dashboard } from "@/lib/feed-types"

const api = createFeedClient()

const nav = [
  { title: "Feeds", icon: DatabaseIcon, href: "/feeds" },
  { title: "Studies", icon: FlaskConicalIcon, href: "/studies/" },
  { title: "Runs", icon: HistoryIcon, href: "/studies/runs" },
  { title: "Ledger", icon: BookOpenIcon, href: "/studies/ledger" },
]

function errorMessage(error: unknown) {
  return error instanceof Error ? error.message : String(error)
}

export default function App() {
  const [period, setPeriod] = useState<CoveragePeriod>({ kind: "30d" })
  const [snapshot, setSnapshot] = useState<Dashboard>()
  const [refresh, setRefresh] = useState(0)
  const [loadError, setLoadError] = useState("")
  const [actionError, setActionError] = useState("")
  const [receipt, setReceipt] = useState("")
  const [syncing, setSyncing] = useState<string | null>(null)
  const active = snapshot?.jobs.some(jobActive) ?? false

  useEffect(() => {
    const controller = new AbortController()
    void api.dashboard(period, controller.signal).then((value) => {
      if (controller.signal.aborted) return
      setSnapshot(value)
      setLoadError("")
    }).catch((error: unknown) => {
      if (!controller.signal.aborted) setLoadError(errorMessage(error))
    })
    return () => controller.abort()
  }, [period, refresh])

  useEffect(() => {
    if (!active) return
    const handle = window.setTimeout(() => setRefresh((value) => value + 1), 3000)
    return () => window.clearTimeout(handle)
  }, [active, refresh])

  async function sync(id: string) {
    if (!snapshot || syncing !== null) return
    setSyncing(id)
    setReceipt("")
    setActionError("")
    try {
      const job = await api.sync(id, snapshot.period)
      setReceipt(`Job #${job} accepted`)
      setRefresh((value) => value + 1)
    } catch (error) {
      setActionError(errorMessage(error))
    } finally {
      setSyncing(null)
    }
  }

  return (
    <TooltipProvider>
      <SidebarProvider>
        <Sidebar>
          <SidebarHeader className="px-4 py-4">
            <a href="/feeds" className="flex items-center gap-2 text-sm font-semibold">
              <span className="grid size-7 place-items-center rounded-lg border"><DatabaseIcon className="size-3.5" /></span>
              Glitch Lab
            </a>
          </SidebarHeader>
          <SidebarContent>
            <SidebarGroup>
              <SidebarGroupLabel>Research</SidebarGroupLabel>
              <SidebarGroupContent>
                <SidebarMenu>
                  {nav.map((item) => (
                    <SidebarMenuItem key={item.title}>
                      <SidebarMenuButton asChild isActive={item.title === "Feeds"}>
                        <a href={item.href} aria-current={item.title === "Feeds" ? "page" : undefined}>
                          <item.icon /><span>{item.title}</span>
                        </a>
                      </SidebarMenuButton>
                    </SidebarMenuItem>
                  ))}
                  <SidebarMenuItem><SidebarMenuButton disabled><ListChecksIcon /> Jobs</SidebarMenuButton></SidebarMenuItem>
                </SidebarMenu>
              </SidebarGroupContent>
            </SidebarGroup>
          </SidebarContent>
        </Sidebar>
        <SidebarInset className="min-w-0">
          <header className="flex min-h-12 flex-wrap items-center gap-2 border-b px-4">
            <SidebarTrigger aria-label="Toggle navigation" />
            <Separator orientation="vertical" className="data-[orientation=vertical]:h-4" />
            <span className="text-sm text-muted-foreground">{window.location.host}</span>
            <Badge variant="outline" className="ml-auto">Live eligible: false</Badge>
          </header>
          <div className="mx-auto grid w-full max-w-[100rem] gap-5 p-4 sm:p-6 lg:p-8">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h1 className="text-2xl font-semibold tracking-tight sm:text-3xl">Data feeds</h1>
              {snapshot && <Badge variant="secondary">{active ? "Jobs active" : "Jobs idle"}</Badge>}
            </div>
            {snapshot?.notice && (
              <Alert>
                <DatabaseIcon aria-hidden="true" />
                <AlertTitle><Badge variant="outline">{snapshot.notice}</Badge></AlertTitle>
                <AlertDescription>Synthetic coverage and latency. Sync simulates a job in this browser.</AlertDescription>
              </Alert>
            )}
            {(loadError || actionError) && (
              <Alert role="alert">
                <AlertCircleIcon aria-hidden="true" />
                <AlertTitle>{actionError ? "Sync failed" : "Feed service unavailable"}</AlertTitle>
                <AlertDescription>{actionError || loadError}</AlertDescription>
                {loadError && <Button onClick={() => setRefresh((value) => value + 1)} size="sm" variant="outline">Retry</Button>}
              </Alert>
            )}
            {receipt && <p role="status" className="text-sm text-muted-foreground">{receipt}</p>}
            {snapshot ? <FeedsPage snapshot={snapshot} onPeriod={setPeriod} onSync={(id) => void sync(id)} syncing={syncing} /> :
              !loadError && <Skeleton className="h-80 w-full" aria-label="Loading feeds" />}
          </div>
        </SidebarInset>
      </SidebarProvider>
    </TooltipProvider>
  )
}
