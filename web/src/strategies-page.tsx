import { useEffect, useState, type FormEvent } from "react"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Dialog, DialogClose, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, DialogTrigger } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Skeleton } from "@/components/ui/skeleton"
import { createFeedsClient, type FeedSummary } from "@/lib/feeds-api"
import { activeRun, createStrategiesClient, parseBacktest, strategyHref, type Backtest, type Id, type RunEntry, type Strategy, type StrategyDetail } from "@/lib/strategies-api"
import { PythonEditor } from "./python-editor"
import { RunStatus, StrategyResult } from "./strategy-results"

const api = createStrategiesClient()
const feedsApi = createFeedsClient()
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
type Draft = { version: number; source: string; original: string }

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

function Source({ source, setSource, disabled, dirty }: {
  source: string; setSource: (source: string) => void; disabled: boolean; dirty?: boolean
}) {
  const [dialog, setDialog] = useState<Template | null>(null)
  return <>
    <div className="flex flex-wrap items-center justify-between gap-2">
      <span className="text-sm font-medium">Python source</span>
      <div className="flex flex-wrap gap-2">
        {(Object.keys(templates) as Template[]).map(name => <Button key={name} type="button" size="sm" variant="outline" disabled={disabled}
          onClick={() => dirty ? setDialog(name) : setSource(templates[name])}>{name}</Button>)}
      </div>
    </div>
    <PythonEditor source={source} onChange={setSource} readOnly={disabled} />
    <Dialog open={dialog !== null} onOpenChange={open => { if (!open) setDialog(null) }}>
      <DialogContent>
        <DialogHeader><DialogTitle>Replace draft with {dialog}?</DialogTitle>
          <DialogDescription>This replaces the Python source currently in the editor.</DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <DialogClose asChild><Button type="button" variant="outline">Keep editing</Button></DialogClose>
          <Button type="button" onClick={() => { if (dialog) setSource(templates[dialog]); setDialog(null) }}>Load template</Button>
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

  useEffect(() => {
    let closed = false
    api.list().then(list => { if (!closed) setStrategies(list) }, error => { if (!closed) setLoadError(errorText(error)) })
    return () => { closed = true }
  }, [retry])

  async function create(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const name = String(new FormData(event.currentTarget).get("name") ?? "").trim()
    if (!name || !source.trim()) { setError("Enter a name and Python source."); return }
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
          <Source source={source} setSource={setSource} disabled={creating} dirty={!Object.values(templates).includes(source)} />
          <Failure error={error} />
          <Button type="submit" className="justify-self-start" disabled={creating}>{creating ? "Creating…" : "Create strategy"}</Button>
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
          <a href={strategyHref(strategy.id)}>{strategy.name}</a>
        </Button>)}
      </CardContent>
    </Card>
  </div>
}

function BacktestForm({ feeds, version, dirty, disabled, start }: {
  feeds: FeedSummary[]; version: number; dirty: boolean; disabled: boolean; start: (form: FormData) => void
}) {
  const [feed, setFeed] = useState("")
  return <Card>
    <CardHeader><CardTitle>Backtest version {version}</CardTitle>
      <CardDescription>{dirty ? "This run uses the saved source. Save a new version to run your draft." : "Choose the hourly candle feed and UTC date range."}</CardDescription>
    </CardHeader>
    <CardContent>
      <form className="grid gap-4" onSubmit={event => {
        event.preventDefault()
        const form = new FormData(event.currentTarget)
        form.set("feed_id", feed)
        start(form)
      }}>
        <div className="grid gap-2 text-sm font-medium">
          <label htmlFor="backtest-feed">Hourly candle feed</label>
          <Options id="backtest-feed" value={feed} onChange={setFeed} placeholder={feeds.length ? "Select a feed" : "No hourly feeds available"}
            options={feeds.map(({ feed }) => ({ value: feed.id, label: feed.id }))} />
        </div>
        <div className="grid grid-cols-2 gap-3">
          <label className="grid gap-2 text-sm font-medium">Start (UTC)<Input name="start" type="date" required /></label>
          <label className="grid gap-2 text-sm font-medium">End (UTC)<Input name="end" type="date" required /></label>
        </div>
        <label className="grid gap-2 text-sm font-medium">Fee (basis points)<Input name="fee_bps" type="number" step="any" min="0" required /></label>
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

function RunPanel({ id, revision, cancel, busy }: { id: string; revision: number; cancel: () => void; busy: boolean }) {
  const [run, setRun] = useState<Backtest | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [retry, setRetry] = useState(0)

  useEffect(() => {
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

  return <div className="grid min-w-0 content-start gap-2">
    <Failure error={error} />
    {error && <Button type="button" variant="outline" onClick={() => setRetry(value => value + 1)}>Retry run detail</Button>}
    {!run && !error && <Skeleton className="h-32" />}
    {run && <>
      {activeRun(run.state) && <Button type="button" variant="outline" disabled={busy || Boolean(error)} onClick={cancel} className="justify-self-start">Cancel trial #{run.trial_number}</Button>}
      <StrategyResult run={run} />
    </>}
  </div>
}

function loadDraft(detail: StrategyDetail, version: number): Draft {
  const source = detail.versions.find(entry => entry.version === version)?.source
    ?? (version === (detail.version ?? Math.max(...detail.versions.map(entry => entry.version))) ? detail.source : undefined)
  if (source === undefined) throw new Error(`The API did not return source for version ${version}.`)
  return { version, source, original: source }
}

function latest(detail: StrategyDetail) {
  return detail.version ?? Math.max(...detail.versions.map(entry => entry.version))
}

function StrategyWorkspace({ id, navigate }: { id: string; navigate: (href: string) => void }) {
  const [detail, setDetail] = useState<StrategyDetail | null>(null)
  const [draft, setDraft] = useState<Draft | null>(null)
  const [loadError, setLoadError] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [feedError, setFeedError] = useState<string | null>(null)
  const [notice, setNotice] = useState("")
  const [busy, setBusy] = useState(false)
  const [feeds, setFeeds] = useState<FeedSummary[]>([])
  const [retry, setRetry] = useState(0)
  const [revision, setRevision] = useState(0)
  const [selected, setSelected] = useState("")
  const [comparison, setComparison] = useState("")
  const [versionPrompt, setVersionPrompt] = useState<number | null>(null)
  const { runs, error: historyError } = useRunHistory(id, revision)

  useEffect(() => {
    let closed = false
    async function load() {
      try {
        const detail = await api.detail(id)
        if (closed) return
        setDraft(loadDraft(detail, latest(detail)))
        setDetail(detail)
        setLoadError(null)
      } catch (error) {
        if (!closed) setLoadError(errorText(error))
      }
    }
    void load()
    feedsApi.list(new Date().toISOString().slice(0, 7)).then(result => {
      if (!closed) {
        setFeeds(result.feeds.filter(({ feed, enabled }) => enabled !== false && feed.dataset === "candles" && feed.interval_minutes === 60))
        setFeedError(null)
      }
    }, error => { if (!closed) setFeedError(errorText(error)) })
    return () => { closed = true }
  }, [id, retry])

  async function action(operation: () => Promise<void>) {
    setBusy(true)
    setError(null)
    setNotice("")
    try { await operation() }
    catch (error) { setError(errorText(error)) }
    finally { setBusy(false) }
  }

  function switchVersion(version: number) {
    if (!detail) return
    try {
      setDraft(loadDraft(detail, version))
      setError(null)
    } catch (error) { setError(errorText(error)) }
  }

  const dirty = Boolean(draft && draft.source !== draft.original)
  const runOptions = (runs ?? []).map(run => ({
    value: String(run.id), label: `#${run.trial_number} · ${run.state}${run.mock ? " · MOCK" : ""}`,
  }))
  const primary = selected || runOptions[0]?.value || ""

  function cancel(run: Id) {
    void action(async () => {
      await api.cancel(run)
      setNotice("Cancellation requested. The run status comes from the server.")
      setRevision(value => value + 1)
    })
  }

  return <>
    <Button variant="link" className="justify-self-start px-0" asChild><a href="/strategies">All strategies</a></Button>
    <Failure error={loadError ?? error} />
    {loadError && <Button variant="outline" onClick={() => { setLoadError(null); setRetry(value => value + 1) }}>Retry strategy</Button>}
    {notice && <p role="status" className="text-sm">{notice}</p>}
    {!detail && !loadError && <Skeleton className="h-64" />}
    {detail && draft && <>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="break-all text-xl font-semibold">{detail.name}</h2>
        <Dialog>
          <DialogTrigger asChild><Button variant="outline" disabled={busy}>Archive strategy</Button></DialogTrigger>
          <DialogContent>
            <DialogHeader><DialogTitle>Archive {detail.name}?</DialogTitle>
              <DialogDescription>Removes the strategy from the active list. Unsaved edits in this editor will be lost.</DialogDescription></DialogHeader>
            <DialogFooter>
              <DialogClose asChild><Button variant="outline">Keep strategy</Button></DialogClose>
              <DialogClose asChild><Button variant="destructive" onClick={() => void action(async () => { await api.remove(id); navigate("/strategies") })}>Archive</Button></DialogClose>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      </div>
      <div className="grid min-w-0 items-start gap-4 lg:grid-cols-[minmax(0,1.8fr)_minmax(0,1fr)]">
        <Card>
          <CardHeader><CardTitle>Strategy editor</CardTitle></CardHeader>
          <CardContent className="grid gap-4">
            <div className="grid max-w-xs gap-2 text-sm font-medium">
              <label htmlFor="strategy-version">Version history</label>
              <Options id="strategy-version" value={String(draft.version)} placeholder="Select a version"
                options={detail.versions.toSorted((a, b) => b.version - a.version).map(entry => ({
                  value: String(entry.version), label: `Version ${entry.version}${entry.version === latest(detail) ? " · latest" : ""}`,
                }))}
                onChange={value => {
                  if (busy) return
                  if (dirty) setVersionPrompt(Number(value))
                  else switchVersion(Number(value))
                }} />
            </div>
            <Source key={draft.version} source={draft.source} setSource={source => setDraft(current => current && { ...current, source })} disabled={busy} dirty={dirty} />
            <Button className="justify-self-start" disabled={busy || !dirty || !draft.source.trim()} onClick={() => void action(async () => {
              await api.save(id, draft.source)
              // A version was created even if the following read fails.
              setDraft(current => current && { ...current, original: current.source })
              try {
                const updated = await api.detail(id)
                setDraft(loadDraft(updated, latest(updated)))
                setDetail(updated)
                setNotice(`Saved version ${latest(updated)}.`)
              } catch (error) {
                setNotice("The server accepted the save. Reload this page to open the saved version.")
                throw error
              }
            })}>Save as new version</Button>
          </CardContent>
        </Card>
        <div className="grid gap-2">
          <Failure error={feedError} />
          <BacktestForm feeds={feeds} version={draft.version} dirty={dirty} disabled={busy}
            start={form => void action(async () => {
              const run = await api.start(id, parseBacktest(draft.version, form))
              setSelected(String(run))
              setComparison("")
              setRevision(value => value + 1)
            })} />
        </div>
      </div>
    </>}
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2">Past runs {runs && <Badge variant="outline">N = {runs.length}</Badge>}</CardTitle>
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
    <div className={comparison ? "grid min-w-0 gap-4 lg:grid-cols-2" : "grid min-w-0 gap-4"}>
      {primary && <RunPanel key={`primary-${primary}`} id={primary} revision={revision} busy={busy} cancel={() => cancel(primary)} />}
      {comparison && comparison !== primary && <RunPanel key={`compare-${comparison}`} id={comparison} revision={revision} busy={busy} cancel={() => cancel(comparison)} />}
    </div>
    <Dialog open={versionPrompt !== null} onOpenChange={open => { if (!open) setVersionPrompt(null) }}>
      <DialogContent>
        <DialogHeader><DialogTitle>Discard unsaved edits?</DialogTitle>
          <DialogDescription>Opening version {versionPrompt} replaces your current draft.</DialogDescription></DialogHeader>
        <DialogFooter>
          <DialogClose asChild><Button variant="outline">Keep editing</Button></DialogClose>
          <Button onClick={() => { if (versionPrompt !== null) switchVersion(versionPrompt); setVersionPrompt(null) }}>Open version</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  </>
}

export function StrategiesPage({ id, navigate }: { id: string | null; navigate: (href: string) => void }) {
  return id === null ? <StrategyList navigate={navigate} /> : <StrategyWorkspace key={id} id={id} navigate={navigate} />
}
