import { lazy, Suspense, useEffect, useState, type CSSProperties } from "react"
import { CircleAlert } from "lucide-react"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Breadcrumb, BreadcrumbItem, BreadcrumbList, BreadcrumbPage } from "@/components/ui/breadcrumb"
import { Button } from "@/components/ui/button"
import { Separator } from "@/components/ui/separator"
import { SidebarInset, SidebarProvider, SidebarTrigger } from "@/components/ui/sidebar"
import { Skeleton } from "@/components/ui/skeleton"
import { TooltipProvider } from "@/components/ui/tooltip"
import { createFeedsClient, type DatasetDetail, type FeedDetail as Detail, type FeedList, type FeedSummary, type HealthEntry, type Job } from "@/lib/feeds-api"
import { formatAge, isActiveJob } from "@/lib/feed-format"
import { pollFeedRequests } from "@/lib/feed-polling"
import { AddFeed } from "./add-feed"
import { ArchivePage } from "./archive-page"
import { FeedsPage } from "./feeds-page"
import { canonicalDashboardLocation, containerRoute, dataPages, jobHref, marketSection, selectedJobId } from "@/lib/dashboard-routes"
import { marketRoute } from "@/markets/api"
import { strategyPath } from "@/lib/strategies-api"
import { JobsPage } from "./jobs-page"

import { DashboardSidebar } from "./dashboard-sidebar"
import { AssetClassFilter } from "./asset-class-filter"
import { matchesAssetClass, type AssetClassSelection } from "@/lib/asset-class"

const CompaniesPage = lazy(() => import("./markets/companies-page").then(module => ({ default: module.CompaniesPage })))
const NewsPage = lazy(() => import("./markets/news-page").then(module => ({ default: module.NewsPage })))
const LiveSourcesPage = lazy(() => import("./live-sources-page").then(module => ({ default: module.LiveSourcesPage })))
const MarketsPage = lazy(() => import("./markets/markets-page").then(module => ({ default: module.MarketsPage })))
const SystemPage = lazy(() => import("./system-page").then(module => ({ default: module.SystemPage })))
const StrategiesPage = lazy(() => import("./strategies-page").then(module => ({ default: module.StrategiesPage })))
const LabPage = lazy(() => import("./lab-page").then(module => ({ default: module.LabPage })))
const FeedDetail = lazy(() => import("./feed-detail").then(module => ({ default: module.FeedDetail })))
const api = createFeedsClient()
const StudyPage = lazy(() => import("./study-page").then(module => ({ default: module.StudyPage })))
function readLocation() {
  const href = canonicalDashboardLocation(window.location.pathname, window.location.search)
  if (href !== window.location.pathname + window.location.search) {
    window.history.replaceState(null, "", href + window.location.hash)
  }
  return href
}

function message(error: unknown) {
  return error instanceof Error ? error.message : String(error)
}

function feedId(path: string) {
  const match = /^\/data\/(?:feeds|archive)\/([^/]+)\/?$/.exec(path)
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
  const [location, setLocation] = useState(readLocation)
  const [path, search] = location.split("?")
  const params = new URLSearchParams(search)
  const [assetClass, setAssetClass] = useState<AssetClassSelection>("all")
  const [period, setPeriod] = useState(() => new Date().toISOString().slice(0, 7))
  const [loaded, setSnapshot] = useState<Snapshot | null>(null)
  const [detailResult, setDetail] = useState<{ path: string; period: string; data: Detail | DatasetDetail | null; error: string | null } | null>(null)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [actionError, setActionError] = useState<string | null>(null)
  const [receipt, setReceipt] = useState<{ message: string; jobId: number } | null>(null)
  const [pending, setPending] = useState<string | null>(null)
  const [revision, refresh] = useState(0)
  const id = feedId(path)
  const currentDetail = detailResult?.path === path && detailResult.period === period ? detailResult : null
  const dataTab = path.split("/")[2] ?? "feeds"
  const companies = /^\/markets\/companies(?:\/([a-z0-9-]{1,80}))?$/.exec(path)
  const markets = marketRoute(path)
  const marketPlaceholder = marketSection(path)
  const marketPage = markets !== undefined || marketPlaceholder !== undefined
  const jobsPage = dataTab === "jobs"
  const liveSources = path === "/data/live-sources"
  const quality = dataTab === "quality" && path === "/data/quality"
  const system = containerRoute(path)
  const study = /^\/strategies\/lab\/([1-9]\d{0,18}|ledger|maker-competition)$/.exec(path)?.[1]
  const strategy = strategyPath(path)
  const archive = dataTab === "archive"
  const mode = jobsPage ? "Jobs" : archive ? "Archive" : "Feeds"
  const dataTitle = dataPages.find(([key]) => key === dataTab)?.[1] ?? "Feeds"
  const title = system ? "Containers" : strategy !== undefined || study ? "Strategies"
    : companies ? "Companies" : marketPlaceholder ?? (marketPage ? "Markets" : dataTitle)
  const active = system ? "/containers" : strategy !== undefined || study ? "/strategies"
    : companies ? "/markets/companies" : marketPage ? (marketPlaceholder ? path : "/markets") : `/data/${dataTab}`
  const snapshot = loaded?.mode === mode ? loaded : null

  useEffect(() => {
    const onPop = () => setLocation(readLocation())
    window.addEventListener("popstate", onPop)
    return () => window.removeEventListener("popstate", onPop)
  }, [])

  useEffect(() => {
    if (title === "Containers" || study || strategy !== undefined || liveSources || quality || marketPage) return
    return pollFeedRequests(async signal => {
      const [archiveResult, liveResult, jobs, health, detail] = await Promise.allSettled([
        archive ? api.list(period) : Promise.resolve(null),
        mode === "Feeds" ? api.live() : Promise.resolve(null),
        api.jobs(),
        mode === "Feeds" ? api.health() : Promise.resolve({ feeds: [] }),
        id ? (archive ? api.detail(id, period) : api.liveDetail(id)) : Promise.resolve(null),
      ])
      if (signal.aborted) return false
      if (archiveResult.status === "rejected") throw archiveResult.reason
      if (liveResult.status === "rejected") throw liveResult.reason
      const list = archiveResult.value
      const live = liveResult.value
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
      return mode === "Feeds" || list?.mock === true || jobs.status === "rejected"
        || detail.status === "rejected" || jobs.value.jobs.some(isActiveJob) || list?.datasets.some(feed => feed.status === "syncing") === true
    }, error => setLoadError(message(error)))
  }, [period, id, path, archive, mode, revision, study, strategy, liveSources, quality, marketPage, title])

  function navigate(href: string) {
    window.history.pushState(null, "", href)
    setLocation(readLocation())
  }

  async function mutate(key: string, operation: () => Promise<{ message: string; jobId: number }>) {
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

  async function submitBackfill(feed: string, jobPeriod: string) {
    const { job_id: jobId } = await api.sync(feed, jobPeriod)
    return { message: `Backfill accepted as job #${jobId}.`, jobId }
  }

  const stalled = snapshot?.health.filter(feed => feed.follow_state === "stalled") ?? []

  return (
    <TooltipProvider>
      <SidebarProvider style={{ "--sidebar-width": "13rem" } as CSSProperties}>
        <DashboardSidebar active={active} navigate={navigate} />
        <SidebarInset className="grid-bg min-w-0">
          <header className="flex min-h-12 flex-wrap items-center gap-2 border-b px-4 py-2">
            <SidebarTrigger />
            <Separator orientation="vertical" className="mx-1 data-[orientation=vertical]:h-4" />
            <Breadcrumb><BreadcrumbList><BreadcrumbItem><BreadcrumbPage>{title}</BreadcrumbPage></BreadcrumbItem></BreadcrumbList></Breadcrumb>
            <div className="ml-auto flex flex-wrap items-center gap-2">
              <span data-dashboard-host className="hidden text-xs text-muted-foreground sm:inline">{window.location.host}</span>
              {!system && <><Badge variant="outline">{study || liveSources || quality || marketPage || companies || strategy !== undefined ? "Research only" : loadError || snapshot?.errors.length ? "API error" : stalled.length ? "Stalled feeds" : snapshot ? "Research only" : "Loading"}</Badge>
              <Badge variant="outline">Live eligibility: false</Badge></>}
            </div>
          </header>
          <section className="grid min-w-0 gap-4 p-3 sm:p-5" aria-labelledby="page-title">
            <div>
              <h1 id="page-title" className="text-2xl font-semibold tracking-tight">{title}</h1>
              <span className="bar-accent mt-2 h-[3px] w-16 bg-primary" aria-hidden="true" />
            </div>
            {system ? <Suspense fallback={<Skeleton className="h-64 w-full" />}><SystemPage key={path} route={system} navigate={navigate} /></Suspense>
              : study ? <Suspense fallback={<Skeleton className="h-64 w-full" />}><StudyPage key={study} id={study} params={params} navigate={navigate} /></Suspense>
              : strategy !== undefined ? <Suspense fallback={<Skeleton className="h-64 w-full" />}><StrategiesPage id={strategy} params={params} navigate={navigate} /></Suspense>
              : companies ? <Suspense fallback={<Skeleton className="h-64 w-full" />}><CompaniesPage key={path} id={companies[1] ?? null} /></Suspense>
              : marketPlaceholder === "News" ? <Suspense fallback={<Skeleton className="h-64 w-full" />}><NewsPage params={params} navigate={navigate} /></Suspense>
              : markets ? <Suspense fallback={<Skeleton className="h-64 w-full" />}><MarketsPage route={markets} navigate={navigate} /></Suspense>
              : liveSources ? <Suspense fallback={<Skeleton className="h-64 w-full" />}><LiveSourcesPage /></Suspense>
              : quality ? <Suspense fallback={<Skeleton className="h-64 w-full" />}><LabPage path="/series-quality" /></Suspense> : <>
            {snapshot && !jobsPage && <AssetClassFilter value={assetClass} onChange={setAssetClass} />}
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
            {receipt && <p role="status" className="text-sm">{receipt.message} <Button variant="link" asChild><a href={jobHref(receipt.jobId)} onClick={event => {
              if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return
              event.preventDefault()
              navigate(jobHref(receipt.jobId))
            }}>View job #{receipt.jobId}</a></Button></p>}
            {!snapshot && !loadError && <Skeleton className="h-64 w-full" />}
            {snapshot && !loadError && (jobsPage ? (
              <JobsPage selectedId={selectedJobId(params)} retry={job => void mutate(String(job.id), () => submitBackfill(job.feed, job.period))} jobs={snapshot.jobs} cancelRunning={snapshot.cancelRunning} cancelDisabledReason={snapshot.cancelDisabledReason} pending={pending !== null}
                cancel={jobId => void mutate(String(jobId), async () => { const result = await api.cancel(jobId); return { jobId, message: result === "requested" ? `Cancellation requested for job #${jobId}.` : `Cancelled job #${jobId}.` } })} />
            ) : archive ? (
              <ArchivePage period={period} rangeStart={snapshot.rangeStart} rangeEnd={snapshot.rangeEnd} presets={snapshot.presets} setPeriod={value => { if (value !== period) { setPeriod(value); setSnapshot(null) } }} feeds={snapshot.datasets.filter(row => matchesAssetClass(row.feed.class, assetClass))} jobs={snapshot.jobs} pending={pending}
                open={id => navigate(`/data/archive/${encodeURIComponent(id)}`)}
                sync={id => void mutate(id, () => submitBackfill(id, period))} />
            ) : (
              <FeedsPage mock={snapshot.mock} feeds={snapshot.feeds.filter(row => matchesAssetClass(row.feed.class, assetClass))} open={id => navigate(`/data/feeds/${encodeURIComponent(id)}`)}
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
            error={currentDetail?.error ?? loadError} close={() => navigate(archive ? "/data/archive" : "/data/feeds")}
            openArchive={id => navigate(`/data/archive/${encodeURIComponent(id)}`)}
            labelDataset={async label => {
              await api.labelDataset(id, label)
              refresh(value => value + 1)
            }} removeDataset={async () => {
              await api.removeDataset(id)
              navigate("/data/archive")
              refresh(value => value + 1)
            }} setFollowing={async following => {
              await api.setFollowing(id, following)
              refresh(value => value + 1)
            }} testEndpoint={api.testEndpoint} setSource={async source => {
              await api.setSource(id, source)
              refresh(value => value + 1)
            }} setEnabled={async enabled => {
              await api.setEnabled(id, enabled)
              refresh(value => value + 1)
            }} remove={async () => {
              await api.remove(id)
              navigate("/data/feeds")
              refresh(value => value + 1)
            }} /></Suspense>}
        </SidebarInset>
      </SidebarProvider>
    </TooltipProvider>
  )
}
