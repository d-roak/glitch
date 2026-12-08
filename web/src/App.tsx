import { lazy, Suspense, useEffect, useState, type CSSProperties } from "react"
import { Activity, Archive, CircleAlert, Database, FileCode, FlaskConical, ListChecks, ScrollText, Terminal, Container } from "lucide-react"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Breadcrumb, BreadcrumbItem, BreadcrumbList, BreadcrumbPage } from "@/components/ui/breadcrumb"
import { Button } from "@/components/ui/button"
import { Separator } from "@/components/ui/separator"
import {
  Sidebar, SidebarContent, SidebarGroup, SidebarGroupContent, SidebarGroupLabel, SidebarHeader, SidebarInset,
  SidebarMenu, SidebarMenuButton, SidebarMenuItem, SidebarProvider, SidebarTrigger,
} from "@/components/ui/sidebar"
import { Skeleton } from "@/components/ui/skeleton"
import { TooltipProvider } from "@/components/ui/tooltip"
import { createFeedsClient, type DatasetDetail, type FeedDetail as Detail, type FeedList, type FeedSummary, type HealthEntry, type Job } from "@/lib/feeds-api"
import { formatAge, isActiveJob } from "@/lib/feed-format"
import { AddFeed } from "./add-feed"
import { ArchivePage } from "./archive-page"
import { FeedsPage } from "./feeds-page"
import { labPath, labTitle } from "@/lib/lab-api"
import { strategyPath } from "@/lib/strategies-api"
import { JobsPage } from "./jobs-page"

import { systemPath, systemRoutes } from "@/lib/system-api"

const SystemPage = lazy(() => import("./system-page").then(module => ({ default: module.SystemPage })))
const systemNav = ([
  { href: "/system/containers", icon: Container },
  { href: "/system/logs", icon: ScrollText },
  { href: "/system/terminal", icon: Terminal },
] as const).map(({ href, icon }) => ({ href, icon, title: systemRoutes[href], spa: false }))

const StrategiesPage = lazy(() => import("./strategies-page").then(module => ({ default: module.StrategiesPage })))
const LabPage = lazy(() => import("./lab-page").then(module => ({ default: module.LabPage })))
const FeedDetail = lazy(() => import("./feed-detail").then(module => ({ default: module.FeedDetail })))
const api = createFeedsClient()
const dataNav = [
  { title: "Feeds", icon: Database, href: "/feeds", spa: true },
  { title: "Archive", icon: Archive, href: "/archive", spa: true },
]
const nav = [
  { title: "Strategies", icon: FileCode, href: "/strategies", spa: true },
  { title: "Studies", icon: FlaskConical, href: "/studies", spa: true },
  { title: "Runs", icon: Terminal, href: "/runs", spa: true },
  { title: "Ledger", icon: ScrollText, href: "/ledger", spa: true },
  { title: "Hypothesis funnel", icon: FlaskConical, href: "/funnel", spa: true },
  { title: "Compare", icon: ListChecks, href: "/compare", spa: true },
  { title: "Series quality", icon: Activity, href: "/series-quality", spa: true },
  { title: "Maker competition", icon: Activity, href: "/maker-competition", spa: true },
  { title: "Jobs", icon: ListChecks, href: "/jobs", spa: true },
]

function message(error: unknown) {
  return error instanceof Error ? error.message : String(error)
}

function feedId(path: string) {
  const match = /^\/(?:feeds|archive)\/([^/]+)\/?$/.exec(path)
  if (!match) return null
  try { return decodeURIComponent(match[1]) } catch { return match[1] }
}

interface Snapshot extends FeedList {
  mode: string
  feeds: FeedSummary[]
  jobs: Job[]
  cancelDisabledReason: string | null
  cancelRunning: boolean
  health: HealthEntry[]
  errors: string[]
}

export default function App() {
  const [path, setPath] = useState(window.location.pathname)
  const [period, setPeriod] = useState(() => new Date().toISOString().slice(0, 7))
  const [loaded, setSnapshot] = useState<Snapshot | null>(null)
  const [detailResult, setDetail] = useState<{ path: string; period: string; data: Detail | DatasetDetail | null; error: string | null } | null>(null)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [actionError, setActionError] = useState<string | null>(null)
  const [receipt, setReceipt] = useState<string | null>(null)
  const [pending, setPending] = useState<string | null>(null)
  const [revision, refresh] = useState(0)
  const id = feedId(path)
  const currentDetail = detailResult?.path === path && detailResult.period === period ? detailResult : null
  const jobsPage = path === "/jobs" || path === "/jobs/"
  const system = systemPath(path)
  const research = labPath(path)
  const strategy = strategyPath(path)
  const archive = path === "/archive" || path.startsWith("/archive/")
  const mode = jobsPage ? "Jobs" : archive ? "Archive" : "Feeds"
  const title = system ? systemRoutes[system] : strategy !== undefined ? "Strategies" : research ? labTitle(research) : mode
  const snapshot = loaded?.mode === mode ? loaded : null

  useEffect(() => {
    const onPop = () => setPath(window.location.pathname)
    window.addEventListener("popstate", onPop)
    return () => window.removeEventListener("popstate", onPop)
  }, [])

  useEffect(() => {
    if (system || research || strategy !== undefined) return
    let closed = false
    let timer: ReturnType<typeof setTimeout> | undefined
    let shouldPoll = false
    async function load() {
      try {
        const [list, live, [jobs, health, detail]] = await Promise.all([
          archive ? api.list(period) : Promise.resolve(null),
          mode === "Feeds" ? api.live() : Promise.resolve(null),
          Promise.allSettled([
            api.jobs(),
            mode === "Feeds" ? api.health() : Promise.resolve({ feeds: [] }),
            id ? (archive ? api.detail(id, period) : api.liveDetail(id)) : Promise.resolve(null),
          ]),
        ])
        if (closed) return
        const errors = []
        if (jobs.status === "rejected") errors.push(`Jobs: ${message(jobs.reason)}`)
        if (health.status === "rejected") errors.push(`Health: ${message(health.reason)}`)
        setSnapshot({
          mode, errors,
          feeds: live?.feeds ?? [],
          datasets: list?.datasets ?? [],
          rangeStart: list?.rangeStart ?? null,
          rangeEnd: list?.rangeEnd ?? null,
          presets: list?.presets ?? [],
          mock: list?.mock === true || live?.mock === true || (jobs.status === "fulfilled" && jobs.value.mock === true),
          jobs: jobs.status === "fulfilled" ? jobs.value.jobs : [],
          cancelDisabledReason: jobs.status === "fulfilled" ? jobs.value.cancelDisabledReason : "Jobs API unavailable.",
          cancelRunning: jobs.status === "fulfilled" && jobs.value.cancelRunning,
          health: health.status === "fulfilled" ? health.value.feeds : [],
        })
        if (id) setDetail({ path, period, data: detail.status === "fulfilled" ? detail.value : null,
          error: detail.status === "rejected" ? message(detail.reason) : null })
        setLoadError(null)
        shouldPoll = mode === "Feeds" || list?.mock === true || jobs.status === "rejected" || jobs.value.jobs.some(isActiveJob) || list?.datasets.some(feed => feed.status === "syncing") === true
        if (shouldPoll) {
          timer = setTimeout(load, 3000)
        }
      } catch (error) {
        if (!closed) {
          setLoadError(message(error))
          if (shouldPoll) timer = setTimeout(load, 3000)
        }
      }
    }
    void load()
    return () => { closed = true; clearTimeout(timer) }
  }, [period, id, path, archive, mode, revision, research, strategy, system])

  function navigate(href: string) {
    window.history.pushState(null, "", href)
    setPath(href)
  }

  async function mutate(key: string, operation: () => Promise<string>) {
    setPending(key)
    setActionError(null)
    setReceipt(null)
    try {
      setReceipt(await operation())
      refresh(value => value + 1)
    } catch (error) {
      setActionError(message(error))
    } finally {
      setPending(null)
    }
  }

  const stalled = snapshot?.health.filter(feed => feed.follow_state === "stalled") ?? []

  return (
    <TooltipProvider>
      <SidebarProvider style={{ "--sidebar-width": "13rem" } as CSSProperties}>
        <Sidebar>
          <SidebarHeader className="flex-row items-center gap-2 px-4 py-4 font-semibold">
            <Activity className="size-4" aria-hidden="true" /> Glitch
          </SidebarHeader>
          <SidebarContent>
            {[dataNav, nav, systemNav].map((items, index) => (
              <SidebarGroup key={index}>
                {index === 0 && <SidebarGroupLabel>Data</SidebarGroupLabel>}
                {index === 2 && <SidebarGroupLabel>Containers</SidebarGroupLabel>}
                <SidebarGroupContent>
                  <SidebarMenu>
                    {items.map(item => (
                      <SidebarMenuItem key={item.title}>
                        <SidebarMenuButton asChild isActive={title === item.title || (research?.startsWith("/run/") && item.href === "/runs")}>
                          <a href={item.href} aria-current={title === item.title ? "page" : undefined} onClick={event => {
                            if (item.spa && !event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey && event.button === 0) {
                              event.preventDefault()
                              navigate(item.href)
                            }
                          }}>
                            <item.icon /><span>{item.title}</span>
                          </a>
                        </SidebarMenuButton>
                      </SidebarMenuItem>
                    ))}
                </SidebarMenu>
              </SidebarGroupContent>
            </SidebarGroup>
            ))}
          </SidebarContent>
        </Sidebar>
        <SidebarInset className="min-w-0">
          <header className="flex min-h-12 flex-wrap items-center gap-2 border-b px-4 py-2">
            <SidebarTrigger />
            <Separator orientation="vertical" className="mx-1 data-[orientation=vertical]:h-4" />
            <Breadcrumb><BreadcrumbList><BreadcrumbItem><BreadcrumbPage>{title}</BreadcrumbPage></BreadcrumbItem></BreadcrumbList></Breadcrumb>
            <div className="ml-auto flex flex-wrap items-center gap-2">
              <span data-dashboard-host className="hidden text-xs text-muted-foreground sm:inline">{window.location.host}</span>
              {!system && <><Badge variant="outline">{research || strategy !== undefined ? "Research only" : loadError || snapshot?.errors.length ? "API error" : stalled.length ? "Stalled feeds" : snapshot ? "Research only" : "Loading"}</Badge>
              <Badge variant="outline">Live eligibility: false</Badge></>}
            </div>
          </header>
          <section className="grid min-w-0 gap-4 p-3 sm:p-5" aria-labelledby="page-title">
            <h1 id="page-title" className="text-2xl font-semibold tracking-tight">{title}</h1>
            {system ? <Suspense fallback={<Skeleton className="h-64 w-full" />}><SystemPage key={system} route={system} /></Suspense> : strategy !== undefined ? <Suspense fallback={<Skeleton className="h-64 w-full" />}><StrategiesPage id={strategy} navigate={navigate} /></Suspense> : research ? <Suspense fallback={<Skeleton className="h-64 w-full" />}><LabPage key={research} path={research} /></Suspense> : <>
            {snapshot?.mock && <Alert><AlertTitle>MOCK DATA</AlertTitle><AlertDescription>Provider responses are generated offline.</AlertDescription></Alert>}
            {stalled.length > 0 && <Alert variant="destructive">
              <CircleAlert aria-hidden="true" /><AlertTitle>Stalled feeds</AlertTitle>
              <AlertDescription>{stalled.map(feed => `${feed.id} (${formatAge(feed.data_age_seconds)})`).join(", ")}</AlertDescription>
            </Alert>}
            {(loadError || actionError || Boolean(snapshot?.errors.length)) && <Alert variant="destructive" role="alert">
              <CircleAlert aria-hidden="true" /><AlertTitle>Dashboard request failed</AlertTitle>
              <AlertDescription>
                {[loadError, actionError, ...(snapshot?.errors ?? [])].filter(Boolean).map(error => <p key={error}>{error}</p>)}
                <Button className="mt-2" size="sm" variant="outline" onClick={() => { setActionError(null); refresh(value => value + 1) }}>Refresh data</Button>
              </AlertDescription>
            </Alert>}
            {receipt && <p role="status" className="text-sm">{receipt} <Button variant="link" onClick={() => navigate("/jobs")}>View jobs</Button></p>}
            {!snapshot && !loadError && <Skeleton className="h-64 w-full" />}
            {snapshot && !loadError && (jobsPage ? (
              <JobsPage retry={job => void mutate(String(job.id), async () => {
                const result = await api.sync(job.feed, job.period)
                return `Backfill accepted as job #${result.job_id}.`
              })} jobs={snapshot.jobs} cancelRunning={snapshot.cancelRunning} cancelDisabledReason={snapshot.cancelDisabledReason} pending={pending !== null}
                cancel={jobId => void mutate(String(jobId), async () => { const result = await api.cancel(jobId); return result === "requested" ? `Cancellation requested for job #${jobId}.` : `Cancelled job #${jobId}.` })} />
            ) : archive ? (
              <ArchivePage period={period} rangeStart={snapshot.rangeStart} rangeEnd={snapshot.rangeEnd} presets={snapshot.presets} setPeriod={value => { if (value !== period) { setPeriod(value); setSnapshot(null) } }} feeds={snapshot.datasets} jobs={snapshot.jobs} pending={pending}
                open={id => navigate(`/archive/${encodeURIComponent(id)}`)}
                sync={id => void mutate(id, async () => { const result = await api.sync(id, period); return `Backfill accepted as job #${result.job_id}.` })} />
            ) : (
              <FeedsPage feeds={snapshot.feeds} open={id => navigate(`/feeds/${encodeURIComponent(id)}`)}
                addFeed={<AddFeed connectors={api.connectors} testEndpoint={snapshot.mock ? api.testEndpoint : undefined} create={async feeds => {
                  const [first, ...rest] = feeds
                  if (first && !rest.length) await api.create(first)
                  else await api.createBatch(feeds)
                  refresh(value => value + 1)
                }} />} />
            ))}
            </>}
          </section>
          {id && <Suspense fallback={<p role="status" className="p-4 text-sm">Opening feed detail…</p>}><FeedDetail key={path} id={id} detail={currentDetail?.data ?? null} loading={!currentDetail && !loadError}
            error={currentDetail?.error ?? loadError} close={() => navigate(archive ? "/archive" : "/feeds")}
            setFollowing={async following => {
              await api.setFollowing(id, following)
              refresh(value => value + 1)
            }} setEndpoint={async endpoint => {
              await api.setEndpoint(id, endpoint)
              refresh(value => value + 1)
            }} setEnabled={async enabled => {
              await api.setEnabled(id, enabled)
              refresh(value => value + 1)
            }} remove={async () => {
              await api.remove(id)
              navigate("/feeds")
              refresh(value => value + 1)
            }} /></Suspense>}
        </SidebarInset>
      </SidebarProvider>
    </TooltipProvider>
  )
}
