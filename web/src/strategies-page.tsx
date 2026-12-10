import { AssetClassFilter } from "@/asset-class-filter"
import { matchesAssetClass, type AssetClassSelection } from "@/lib/asset-class"
import { HypothesisDrafts, RunNotes } from "./research-notes"
import { lazy, Suspense, useEffect, useState, type ComponentProps, type FormEvent } from "react"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { LabPage } from "./lab-page"
import { RouteTabs } from "./route-tabs"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, DialogTrigger } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Skeleton } from "@/components/ui/skeleton"
import { activeRun, createStrategiesClient, parseBacktest, strategyHref, type Backtest, type BacktestArchive, type Id, type RunEntry, type Strategy, type StrategyDetail } from "@/lib/strategies-api"
import { RunStatus, StrategyResult } from "./strategy-results"
import { PerformanceRadar } from "./performance-radar"
import { readStrategyDraft, writeStrategyDraft } from "@/lib/strategy-draft"
import { parsePython, STARTER_SOURCE, type BlockGraph } from "@/lib/strategy-blocks"

const LazyPythonEditor = lazy(() => import("./python-editor").then(module => ({ default: module.PythonEditor })))
const LazyBlockEditor = lazy(() => import("./block-editor").then(module => ({ default: module.BlockEditor })))

function PythonEditor(props: ComponentProps<typeof LazyPythonEditor>) {
  return <Suspense fallback={<Skeleton className="h-72 w-full" />}><LazyPythonEditor {...props} /></Suspense>
}

const api = createStrategiesClient()
const templates = {
  "Flat baseline": `from array import array

class Flat:
    def signal(self, batch, params):
        return array("b", [0] * len(batch.candles))
`,
  "Hourly momentum": `from array import array

class Momentum:
    def signal(self, batch, params):
        candles = batch.candles
        signals = array("b")
        for i, candle in enumerate(candles):
            rising = i > 0 and candle.close > candles[i - 1].close
            signals.append(1 if rising else 0)
        return signals
`,
}

type Template = keyof typeof templates
type View = "python" | "blocks"
const templateSources: string[] = [...Object.values(templates), STARTER_SOURCE]

function errorText(error: unknown) {
  return error instanceof Error ? error.message : String(error)
}

function Failure({ error }: { error: string | null }) {
  return error && <Alert variant="destructive" role="alert">
    <AlertTitle>Strategy request failed</AlertTitle>
    <AlertDescription>{error}</AlertDescription>
  </Alert>
}

function Options({ id, value, onChange, options, placeholder }: {
  id: string; value: string; onChange: (value: string) => void; options: { value: string; label: string }[]; placeholder: string
}) {
  return <Select value={value} onValueChange={onChange}>
    <SelectTrigger id={id} className="w-full"><SelectValue placeholder={placeholder} /></SelectTrigger>
    <SelectContent>{options.map(option => <SelectItem key={option.value} value={option.value}>{option.label}</SelectItem>)}</SelectContent>
  </Select>
}

function Source({ source, setSource, disabled, dirty, version, onSave, onBacktest, view, setView, setBlocked }: {
  source: string; setSource: (source: string) => void; disabled: boolean; dirty?: boolean; version?: string; onSave?: () => void; onBacktest?: () => void
  view: View; setView: (view: View) => void; setBlocked: (blocked: boolean) => void
}) {
  const [dialog, setDialog] = useState<{ name: string; source: string } | null>(null)
  const [graph, setGraph] = useState<BlockGraph | null>(() => {
    const parsed = view === "blocks" ? parsePython(source) : null
    return parsed?.ok ? parsed.graph : null
  })
  const [parseError, setParseError] = useState<string | null>(null)

  function openBlocks(text: string) {
    const parsed = parsePython(text)
    if (!parsed.ok) { setParseError(parsed.message); return }
    setParseError(null)
    setGraph(parsed.graph)
    setView("blocks")
  }
  function replace(name: string, next: string) {
    if (!dirty) load(next)
    else setDialog({ name, source: next })
  }
  function load(next: string) {
    setSource(next)
    if (next === STARTER_SOURCE) openBlocks(next)
  }
  const blocks = view === "blocks" && graph !== null

  return <>
    <div className="flex flex-wrap items-center justify-between gap-2">
      <div className="flex gap-1" role="group" aria-label="Editor view">
        <Button type="button" size="sm" variant={blocks ? "ghost" : "secondary"} aria-pressed={!blocks}
          onClick={() => { setParseError(null); setView("python") }}>Python</Button>
        <Button type="button" size="sm" variant={blocks ? "secondary" : "ghost"} aria-pressed={blocks}
          onClick={() => { if (!blocks) openBlocks(source) }}>Blocks</Button>
      </div>
      {!blocks && <div className="flex flex-wrap gap-2">
        {(Object.keys(templates) as Template[]).map(name => <Button key={name} type="button" size="sm" variant="outline" disabled={disabled}
          onClick={() => replace(name, templates[name])}>{name}</Button>)}
      </div>}
    </div>
    {parseError && !blocks && <Alert role="alert">
      <AlertTitle>This Python cannot open as blocks</AlertTitle>
      <AlertDescription className="grid gap-2">
        <span>{parseError}</span>
        <Button type="button" size="sm" variant="outline" className="justify-self-start" disabled={disabled}
          onClick={() => replace("the block starter", STARTER_SOURCE)}>Replace with block starter</Button>
      </AlertDescription>
    </Alert>}
    {blocks
      ? <Suspense fallback={<Skeleton className="h-[30rem] w-full" />}>
        <LazyBlockEditor graph={graph} readOnly={disabled} onChange={setSource} onIssues={issues => setBlocked(issues.length > 0)} />
      </Suspense>
      : <PythonEditor source={source} onChange={setSource} readOnly={disabled} onSave={onSave} onBacktest={onBacktest}
        status={version ? `${dirty ? "Unsaved" : "Saved"} · ${version.slice(0, 12)}` : "New strategy draft"} />}
    <Dialog open={dialog !== null} onOpenChange={open => { if (!open) setDialog(null) }}>
      <DialogContent>
        <DialogHeader><DialogTitle>Replace draft with {dialog?.name}?</DialogTitle>
          <DialogDescription>This replaces the Python source currently in the editor.</DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <DialogClose asChild><Button type="button" variant="outline">Keep editing</Button></DialogClose>
          <Button type="button" onClick={() => { if (dialog) load(dialog.source); setDialog(null) }}>Load {dialog?.name}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  </>
}

function StrategyList({ navigate }: { navigate: (href: string) => void }) {
  const [strategies, setStrategies] = useState<Strategy[] | null>(null)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [source, setSource] = useState(templates["Flat baseline"])
  const [creating, setCreating] = useState(false)
  const [retry, setRetry] = useState(0)
  const [view, setView] = useState<View>("python")
  const [blocked, setBlocked] = useState(false)

  useEffect(() => {
    let closed = false
    api.list().then(list => { if (!closed) setStrategies(list) }, error => { if (!closed) setLoadError(errorText(error)) })
    return () => { closed = true }
  }, [retry])

  async function create(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const name = String(new FormData(event.currentTarget).get("name") ?? "").trim()
    if (!name || !source.trim()) { setError("Enter a name and Python source."); return }
    if (blocked) { setError("Fix the block problems before creating the strategy."); return }
    setCreating(true)
    setError(null)
    try { navigate(strategyHref(await api.create(name, source))) }
    catch (error) { setError(errorText(error)); setCreating(false) }
  }

  return <div className="grid min-w-0 items-start gap-4 lg:grid-cols-[minmax(0,1.8fr)_minmax(0,1fr)]">
    <Card>
      <CardHeader><CardTitle>New strategy</CardTitle><CardDescription>Draft a Python strategy for hourly paper backtests.</CardDescription></CardHeader>
      <CardContent>
        <form className="grid gap-4" onSubmit={create}>
          <label className="grid gap-2 text-sm font-medium">Name<Input name="name" required disabled={creating} /></label>
          <Source source={source} setSource={setSource} disabled={creating} dirty={!templateSources.includes(source)}
            view={view} setView={setView} setBlocked={setBlocked} />
          <Failure error={error} />
          <Button type="submit" className="justify-self-start" disabled={creating || blocked}>{creating ? "Creating…" : "Create strategy"}</Button>
        </form>
      </CardContent>
    </Card>
    <Card>
      <CardHeader><CardTitle>Saved strategies</CardTitle></CardHeader>
      <CardContent className="grid gap-2">
        <Failure error={loadError} />
        {loadError && <Button type="button" variant="outline" onClick={() => { setLoadError(null); setRetry(value => value + 1) }}>Retry list</Button>}
        {!strategies && !loadError && <Skeleton className="h-16" />}
        {strategies?.length === 0 && <p className="text-sm text-muted-foreground">No strategies saved yet.</p>}
        {strategies?.map(strategy => <Button key={strategy.id} variant="outline" className="h-auto justify-start whitespace-normal" asChild>
          <a href={strategyHref(strategy.id)}>{strategy.name}{strategy.read_only && <Badge variant="outline" className="ml-auto">Read-only</Badge>}</a>
        </Button>)}
      </CardContent>
    </Card>
  </div>
}

function BacktestForm({ feeds, mock, version, dirty, disabled, start }: {
  feeds: BacktestArchive[]; mock: boolean; version: string; dirty: boolean; disabled: boolean; start: (form: FormData) => void
}) {
  const [selected, setFeed] = useState("")
  const [assetClass, setAssetClass] = useState<AssetClassSelection>("all")
  const available = feeds.filter(feed => matchesAssetClass(feed.class, assetClass))
  const archive = available.find(({ id }) => id === selected) ?? available[0]
  const feed = archive?.id ?? ""
  const utc = (ms: number) => new Date(ms).toISOString().slice(0, 16)
  return <Card>
    <CardHeader><CardTitle>Backtest <code className="text-sm">{version.slice(0, 12)}</code></CardTitle>
      {mock && <Badge variant="outline" className="w-fit">MOCK</Badge>}
      <CardDescription>{dirty ? "This run uses the saved source. Save a new version to run your draft." : "Choose an hourly archive and UTC hours. The end is exclusive."}</CardDescription>
    </CardHeader>
    <CardContent>
      <form className="grid gap-4" onSubmit={event => {
        event.preventDefault()
        const form = new FormData(event.currentTarget)
        if (!feed) return
        form.set("feed_id", feed)
        start(form)
      }}>
        <AssetClassFilter value={assetClass} onChange={setAssetClass} />
        <div className="grid gap-2 text-sm font-medium">
          <label htmlFor="backtest-feed">Hourly candle feed</label>
          <Options id="backtest-feed" value={feed} onChange={setFeed} placeholder="No hourly archives with coverage"
            options={available.map(({ id }) => ({ value: id, label: id }))} />
        </div>
        {archive && <details className="text-sm text-muted-foreground" open={archive.ranges.length === 1}>
          <summary>Available UTC ranges ({archive.ranges.length})</summary>
          <ul className="mt-1 max-h-32 overflow-auto">
            {archive.ranges.map(([from, to]) => <li key={from}>{utc(from).replace("T", " ")} → {utc(to).replace("T", " ")}</li>)}
          </ul>
        </details>}
        <div key={feed} className="grid grid-cols-2 gap-3">
          <label className="grid gap-2 text-sm font-medium">Start (UTC)<Input name="start" type="datetime-local" step={3600} defaultValue={archive && utc(archive.start)} required /></label>
          <label className="grid gap-2 text-sm font-medium">End (UTC)<Input name="end" type="datetime-local" step={3600} defaultValue={archive && utc(archive.end)} required /></label>
        </div>
        <label className="grid gap-2 text-sm font-medium">Fee (basis points)<Input key={String(mock)} name="fee_bps" type="number" step="any" min="0" aria-describedby="backtest-fee-range" defaultValue={mock ? "4.5" : undefined} required />
          <span id="backtest-fee-range" className="text-sm font-normal text-muted-foreground">0 or more, below 10,000.</span>
        </label>
        {mock && <p className="text-sm text-muted-foreground">Mock replay assumes zero funding.</p>}
        <label className="grid gap-2 text-sm font-medium">Parameters (JSON)
          <textarea name="params" defaultValue="{}" required rows={3}
            className="rounded-md border bg-input/30 px-3 py-2 font-mono text-sm focus-visible:outline-ring" />
        </label>
        <Button type="submit" className="justify-self-start" disabled={disabled || !feed}>Run backtest</Button>
      </form>
    </CardContent>
  </Card>
}

function useRunHistory(id: string, revision: number) {
  const [runs, setRuns] = useState<RunEntry[] | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    let closed = false
    let timer: ReturnType<typeof setTimeout>
    async function load() {
      try {
        const list = await api.runs(id)
        if (closed) return
        setRuns(list.toSorted((a, b) => b.trial_number - a.trial_number))
        setError(null)
        if (!list.some(run => activeRun(run.state))) return
      } catch (error) {
        if (closed) return
        setError(errorText(error))
        return
      }
      timer = setTimeout(load, 2000)
    }
    void load()
    return () => { closed = true; clearTimeout(timer) }
  }, [id, revision])

  return { runs, error }
}

function useRunDetail(id: string, revision: number) {
  const [run, setRun] = useState<Backtest | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [retry, setRetry] = useState(0)

  useEffect(() => {
    if (!id) return
    let closed = false
    let timer: ReturnType<typeof setTimeout>
    async function load() {
      try {
        const result = await api.run(id)
        if (closed) return
        setRun(result)
        setError(null)
        if (activeRun(result.state)) timer = setTimeout(load, 2000)
      } catch (error) {
        if (!closed) setError(errorText(error))
      }
    }
    void load()
    return () => { closed = true; clearTimeout(timer) }
  }, [id, revision, retry])

  return { run, error, retry: () => setRetry(value => value + 1) }
}

function RunPanel({ id, result, cancel, busy }: { id: string; result: ReturnType<typeof useRunDetail>; cancel: () => void; busy: boolean }) {
  const { run, error, retry } = result
  return <div className="grid min-w-0 content-start gap-2">
    <Failure error={error} />
    {error && <Button type="button" variant="outline" onClick={retry}>Retry run detail</Button>}
    {!run && !error && <Skeleton className="h-32" />}
    {run && <>
      {activeRun(run.state) && <Button type="button" variant="outline" disabled={busy || Boolean(error)} onClick={cancel} className="justify-self-start">Cancel trial #{run.trial_number}</Button>}
      <StrategyResult run={run} />
      <RunNotes id={id} />
    </>}
  </div>
}

function RunResults({ primary, comparison, revision, busy, cancel }: {
  primary: string; comparison: string; revision: number; busy: boolean; cancel: (id: string) => void
}) {
  const first = useRunDetail(primary, revision)
  const second = useRunDetail(comparison, revision)
  const runs = [first.run, second.run].filter((run): run is Backtest => run?.state === "done" && Boolean(run.summary?.metrics?.length))
  return <>
    {runs.length > 0 && <PerformanceRadar runs={runs} />}
    <div className={comparison ? "grid min-w-0 gap-4 lg:grid-cols-2" : "grid min-w-0 gap-4"}>
      <RunPanel id={primary} result={first} busy={busy} cancel={() => cancel(primary)} />
      {comparison && <RunPanel id={comparison} result={second} busy={busy} cancel={() => cancel(comparison)} />}
    </div>
  </>
}

function StrategyWorkspace({ id, tab, navigate }: { id: string; tab: string; navigate: (href: string) => void }) {
  const [detail, setDetail] = useState<StrategyDetail | null>(null)
  const [recovered, setRecovered] = useState(false)
  const [draftUnavailable, setDraftUnavailable] = useState(false)
  const [source, setSource] = useState("")
  const [version, setVersion] = useState("")
  const [loadError, setLoadError] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [feedError, setFeedError] = useState<string | null>(null)
  const [notice, setNotice] = useState("")
  const [busy, setBusy] = useState(false)
  const [feeds, setFeeds] = useState<BacktestArchive[]>([])
  const [mock, setMock] = useState(false)
  const [retry, setRetry] = useState(0)
  const [revision, setRevision] = useState(0)
  const [selected, setSelected] = useState("")
  const [comparison, setComparison] = useState("")
  const [view, setView] = useState<View>("python")
  const [blocked, setBlocked] = useState(false)
  const { runs, error: historyError } = useRunHistory(id, revision)

  useEffect(() => {
    let closed = false
    async function load() {
      try {
        const detail = await api.detail(id)
        if (closed) return
        let draft: string | null = null
        if (!detail.read_only) {
          try {
            draft = readStrategyDraft(window.localStorage, id, detail.version)
          } catch {
            setDraftUnavailable(true)
          }
        }
        setRecovered(draft !== null && draft !== detail.source)
        setSource(draft ?? detail.source)
        setVersion(detail.version)
        setDetail(detail)
        setLoadError(null)
      } catch (error) {
        if (!closed) setLoadError(errorText(error))
      }
    }
    void load()
    let timer: ReturnType<typeof setTimeout>
    async function loadArchives() {
      try {
        const { archives, mock } = await api.archives()
        if (closed) return
        setFeeds(archives)
        setMock(mock)
        setFeedError(null)
        if (mock && !archives.length) timer = setTimeout(() => { void loadArchives() }, 3000)
      } catch (error) {
        if (!closed) setFeedError(errorText(error))
      }
    }
    void loadArchives()
    return () => { closed = true; clearTimeout(timer) }
  }, [id, retry])

  async function action(operation: () => Promise<void>) {
    setBusy(true)
    setError(null)
    setNotice("")
    try { await operation() }
    catch (error) { setError(errorText(error)) }
    finally { setBusy(false) }
  }

  const dirty = Boolean(detail && source !== detail.source)
  const historical = Boolean(detail && version !== detail.version)

  useEffect(() => {
    if (!dirty) return
    function confirmLeave(event: BeforeUnloadEvent) {
      event.preventDefault()
      event.returnValue = true
    }
    window.addEventListener("beforeunload", confirmLeave)
    return () => window.removeEventListener("beforeunload", confirmLeave)
  }, [dirty])

  function updateDraft(next: string) {
    if (!detail || detail.read_only || historical || busy) return
    setSource(next)
    if (next === detail.source) setRecovered(false)
    try {
      writeStrategyDraft(window.localStorage, id, detail.version, next, detail.source)
      setDraftUnavailable(false)
    } catch {
      setDraftUnavailable(true)
    }
  }

  function clearDraft() {
    if (!detail) return
    setRecovered(false)
    try {
      const storage = window.localStorage
      if (readStrategyDraft(storage, id, detail.version) === source) {
        writeStrategyDraft(storage, id, detail.version, detail.source, detail.source)
      }
      setDraftUnavailable(false)
    } catch {
      setDraftUnavailable(true)
    }
  }

  function configureBacktest() {
    navigate(`${strategyHref(id)}?tab=backtests`)
  }
  const runOptions = (runs ?? []).map(run => ({
    value: String(run.id), label: `#${run.trial_number} · ${run.state}${run.mock ? " · MOCK" : ""}`,
  }))
  const primary = selected || runOptions[0]?.value || ""

  function save() {
    if (!detail || detail.read_only || historical || busy || blocked || !dirty || !source.trim()) return
    void action(async () => {
      const updated = await api.save(id, source)
      clearDraft()
      setDetail(updated)
      setSource(updated.source)
      setVersion(updated.version)
      setNotice(`Saved version ${updated.version.slice(0, 12)}.`)
    })
  }

  function cancel(run: Id) {
    void action(async () => {
      const result = await api.cancel(run)
      setNotice(result === "cancelled" ? "Backtest cancelled." : "Cancellation requested.")
      setRevision(value => value + 1)
    })
  }

  return <>
    <Button variant="link" className="justify-self-start px-0" asChild><a href="/strategies">All strategies</a></Button>
    <Failure error={loadError ?? error} />
    {loadError && <Button variant="outline" onClick={() => { setLoadError(null); setRetry(value => value + 1) }}>Retry strategy</Button>}
    {notice && <p role="status" className="text-sm">{notice}</p>}
    {!detail && !loadError && <Skeleton className="h-64" />}
    {detail && <>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="break-all text-xl font-semibold">{detail.name}</h2>
        {!detail.read_only && <Dialog>
          <DialogTrigger asChild><Button variant="outline" disabled={busy}>Archive strategy</Button></DialogTrigger>
          <DialogContent>
            <DialogHeader><DialogTitle>Archive {detail.name}?</DialogTitle>
              <DialogDescription>Removes the strategy from the active list. Unsaved edits in this editor will be lost.</DialogDescription></DialogHeader>
            <DialogFooter>
              <DialogClose asChild><Button variant="outline">Keep strategy</Button></DialogClose>
              <DialogClose asChild><Button variant="destructive" onClick={() => void action(async () => { await api.remove(id); clearDraft(); navigate("/strategies") })}>Archive</Button></DialogClose>
            </DialogFooter>
          </DialogContent>
        </Dialog>}
      </div>
      <RouteTabs label="Strategy" active={tab} navigate={navigate} tabs={[
        { key: "code", label: "Code", href: strategyHref(id) },
        { key: "backtests", label: "Backtests", href: `${strategyHref(id)}?tab=backtests` },
        { key: "evidence", label: "Evidence", href: `${strategyHref(id)}?tab=evidence` },
      ]} />
      {tab === "code" && (
        <div className="grid min-w-0 items-start gap-4 md:grid-cols-[11rem_minmax(0,1fr)]">
          <Card>
            <CardHeader><CardTitle>Versions</CardTitle></CardHeader>
            <CardContent className="flex max-h-56 flex-wrap gap-1 overflow-auto md:grid md:max-h-[30rem]">
              {[detail.version, ...detail.versions.filter(hash => hash !== detail.version)].map(hash =>
                <Button key={hash} variant={hash === version ? "secondary" : "ghost"} size="sm"
                  className="justify-start font-mono" aria-pressed={hash === version} title={hash} disabled={busy}
                  onClick={() => setVersion(hash)}>
                  {hash.slice(0, 12)}{hash === detail.version && <span className="font-sans">Current</span>}
                </Button>
              )}
            </CardContent>
          </Card>
          <Card className="min-w-0">
            <CardHeader><CardTitle><code>strategy.py</code></CardTitle></CardHeader>
            <CardContent className="grid min-w-0 gap-4">
              {historical ? <>
                <p className="text-sm text-muted-foreground">Source is available only for the current version.</p>
                <Button variant="outline" className="justify-self-start" onClick={configureBacktest}>Configure backtest</Button>
              </> : detail.read_only ? <>
                <Badge variant="outline" className="justify-self-start">Read-only starter</Badge>
                <PythonEditor key={detail.version} source={detail.source} onChange={setSource} readOnly
                  status={`Read-only · ${detail.version.slice(0, 12)}`} onBacktest={configureBacktest} />
              </> : <>
                {recovered && <Alert role="status"><AlertTitle>Local draft recovered</AlertTitle>
                  <AlertDescription>Save as a new version to keep these edits in the strategy history.</AlertDescription>
                </Alert>}
                {draftUnavailable && dirty && <Alert variant="destructive"><AlertTitle>Draft recovery is unavailable</AlertTitle>
                  <AlertDescription>Save a new version before leaving this strategy.</AlertDescription>
                </Alert>}
                <Source key={detail.version} source={source} setSource={updateDraft} disabled={busy}
                  dirty={dirty} version={detail.version} onSave={dirty && source.trim() ? save : undefined}
                  onBacktest={configureBacktest} view={view} setView={setView} setBlocked={setBlocked} />
                <div className="flex flex-wrap gap-2">
                  <Button disabled={busy || blocked || !dirty || !source.trim()} onClick={save}>Save as new version</Button>
                  {dirty && <Dialog>
                    <DialogTrigger asChild><Button disabled={busy} variant="outline">Discard draft</Button></DialogTrigger>
                    <DialogContent>
                      <DialogHeader><DialogTitle>Discard unsaved edits?</DialogTitle>
                        <DialogDescription>Restore the current saved version of strategy.py.</DialogDescription>
                      </DialogHeader>
                      <DialogFooter>
                        <DialogClose asChild><Button variant="outline">Keep editing</Button></DialogClose>
                        <DialogClose asChild><Button variant="destructive" onClick={() => updateDraft(detail.source)}>Discard</Button></DialogClose>
                      </DialogFooter>
                    </DialogContent>
                  </Dialog>}
                </div>
              </>}
            </CardContent>
          </Card>
        </div>
      )}
      {tab === "backtests" && <div className="grid gap-2">
          <Failure error={feedError} />
          <BacktestForm feeds={feeds} mock={mock} version={version} dirty={dirty && !historical} disabled={busy}
            start={form => void action(async () => {
              const run = await api.start(id, parseBacktest(version, form))
              setSelected(String(run))
              setComparison("")
              setRevision(value => value + 1)
            })} />
        </div>}
      {tab === "evidence" && <><Card>
        <CardHeader><CardTitle>Dashboard trial record</CardTitle></CardHeader>
        <CardContent className="grid gap-2">
          <Failure error={historyError} />
          {!runs && !historyError && <Skeleton className="h-12" />}
          {runs?.length === 0 && <p>No trials recorded.</p>}
          {runs?.map(run => <div key={run.id} className="flex items-center gap-2 text-sm">
            <Button size="sm" variant="link" onClick={() => {
              setSelected(String(run.id))
              setComparison("")
              navigate(`${strategyHref(id)}?tab=backtests`)
            }}>Trial #{run.trial_number}</Button>
            <RunStatus state={run.state} mock={run.mock} />
          </div>)}
        </CardContent>
      </Card>
      <LabPage path="/runs" strategyId={id} />
      </>}
    </>}
    {detail && tab === "backtests" && <><Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2">Dashboard backtests {runs && <Badge variant="outline">N = {runs.length}</Badge>}</CardTitle>
        <CardDescription>Every recorded trial counts, including failed and cancelled runs.</CardDescription>
      </CardHeader>
      <CardContent className="grid gap-4">
        <Failure error={historyError} />
        <Button size="sm" variant="outline" className="justify-self-start" onClick={() => setRevision(value => value + 1)}>Refresh runs</Button>
        {!runs && !historyError && <Skeleton className="h-12" />}
        {runs?.length === 0 && !primary && <p className="text-sm text-muted-foreground">No runs recorded yet.</p>}
        <div className="grid min-w-0 gap-4 lg:grid-cols-2">
          {runOptions.length > 0 && <div className="grid gap-2 text-sm font-medium">
            <label htmlFor="primary-run">Run</label>
            <Options id="primary-run" value={primary} onChange={value => {
              setSelected(value)
              if (value === comparison) setComparison("")
            }} placeholder="Select a trial" options={runOptions} />
          </div>}
          {runOptions.length > 1 && <div className="grid gap-2 text-sm font-medium">
            <label htmlFor="comparison-run">Compare with</label>
            <Options id="comparison-run" value={comparison} onChange={setComparison}
              placeholder="Select a second trial" options={runOptions.filter(option => option.value !== primary)} />
            {comparison && <Button size="sm" variant="ghost" className="justify-self-start" onClick={() => setComparison("")}>Clear comparison</Button>}
          </div>}
        </div>
        {runs?.some(run => activeRun(run.state)) && <ul className="flex flex-wrap gap-3 text-sm" aria-label="Active trials">
          {runs.filter(run => activeRun(run.state)).map(run => <li key={run.id}>
            <Button type="button" variant="outline" size="sm" onClick={() => { setSelected(String(run.id)); if (comparison === String(run.id)) setComparison("") }}>
              Trial #{run.trial_number} <RunStatus state={run.state} mock={run.mock} />
            </Button>
          </li>)}
        </ul>}
      </CardContent>
    </Card>
    {primary && <RunResults key={`${primary}/${comparison}`} primary={primary}
      comparison={comparison === primary ? "" : comparison} revision={revision} busy={busy} cancel={cancel} />}
    </>}
  </>
}

export function StrategiesPage({ id, params, navigate }: {
  id: string | null
  params: URLSearchParams
  navigate: (href: string) => void
}) {
  const view = params.get("view")
  const tab = params.get("tab")
  if (id !== null) return <StrategyWorkspace key={id} id={id} tab={tab === "backtests" || tab === "evidence" ? tab : "code"} navigate={navigate} />
  const catalog = view === "gates" || view === "backtests" ? view : "all"
  return <>
    <RouteTabs label="Strategy catalog" active={catalog} navigate={navigate} tabs={[
      { key: "all", label: "All strategies", href: "/strategies" },
      { key: "backtests", label: "Backtests", href: "/strategies?view=backtests" },
      { key: "gates", label: "Gate status", href: "/strategies?view=gates" },
    ]} />
    {catalog === "all" ? <>
      <StrategyList navigate={navigate} />
      <LabPage key="studies" path="/studies" />
    </> : catalog === "gates" ? <><HypothesisDrafts /><LabPage key="gates" path="/funnel" /></>
      : <><DashboardBacktests /><h2 className="text-lg font-semibold">Lab runs</h2>
        <LabPage key="runs" path="/runs" />
        {params.get("report") === "compare"
          ? <LabPage key="compare" path="/compare" />
          : <a className="justify-self-start text-sm underline" href="/strategies?view=backtests&report=compare">Archived Lab comparison</a>}
      </>}
  </>
}

function DashboardBacktests() {
  const [strategies, setStrategies] = useState<Strategy[] | null>(null)
  const [failure, setFailure] = useState<string | null>(null)
  const [selected, setSelected] = useState("")
  useEffect(() => {
    let closed = false
    void api.list().then(list => {
      if (!closed) setStrategies(list)
    }, error => {
      if (!closed) setFailure(errorText(error))
    })
    return () => { closed = true }
  }, [])
  const id = selected || strategies?.[0]?.id || ""
  return <Card>
    <CardHeader><CardTitle>Dashboard backtests</CardTitle></CardHeader>
    <CardContent className="grid gap-3">
      <Failure error={failure} />
      {!failure && !strategies && <Skeleton className="h-12" />}
      {strategies?.length === 0 && <p>No saved strategies.</p>}
      {id && <>
        <label htmlFor="backtest-strategy" className="text-sm">Strategy</label>
        <Options id="backtest-strategy" value={id} onChange={setSelected} placeholder="Select a strategy"
          options={(strategies ?? []).map(strategy => ({ value: strategy.id, label: strategy.name }))} />
        <DashboardRunList key={id} id={id} />
      </>}
    </CardContent>
  </Card>
}

function DashboardRunList({ id }: { id: string }) {
  const { runs, error } = useRunHistory(id, 0)
  return <>
    <Failure error={error} />
    {!runs && !error && <Skeleton className="h-12" />}
    {runs?.length === 0 && <p>No backtests recorded.</p>}
    {runs?.map(run => <div key={run.id} className="flex items-center gap-2 text-sm">
      <span>Trial #{run.trial_number}</span><RunStatus state={run.state} mock={run.mock} />
    </div>)}
    <a className="justify-self-start text-sm underline" href={`${strategyHref(id)}?tab=backtests`}>Open backtests and compare runs</a>
  </>
}
