import { useEffect, useRef, useState, type FormEvent, type Ref } from "react"
import { RouteTabs } from "./route-tabs"
import { ExternalLink } from "lucide-react"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Skeleton } from "@/components/ui/skeleton"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { createSystemClient, SystemError, systemRows, terminalUrl, visibleLogLines, type LogQuery, type SystemRow } from "@/lib/system-api"

const api = createSystemClient()

function accessDenied(error: unknown) {
  return error instanceof SystemError && (error.status === 401 || error.status === 403)
}

function RequestError({ error, retry }: { error: unknown; retry?: () => void }) {
  return <Alert role="alert" variant="destructive">
    <AlertTitle>{accessDenied(error) ? "Administrator access required" : "Request failed"}</AlertTitle>
    <AlertDescription>{error instanceof Error ? error.message : "The request could not be completed."}</AlertDescription>
    {retry && <Button variant="outline" size="sm" onClick={retry}>Try again</Button>}
  </Alert>
}

const containerFields = [
  ["name", "Container"], ["state", "State"], ["health", "Health"], ["image", "Image"],
  ["since", "Since"], ["restarts", "Restarts"], ["cpu", "CPU"], ["memory", "Memory"], ["ports", "Ports"],
] as const

function display(value: unknown): string {
  if (value === null || value === undefined || value === "") return "—"
  if (Array.isArray(value)) return value.length ? value.map(display).join(", ") : "—"
  if (typeof value === "object") return JSON.stringify(value)
  return String(value)
}

function Containers({ rows, linkNames = false }: { rows: SystemRow[]; linkNames?: boolean }) {
  return <Card className="min-w-0">
    <CardHeader><CardTitle>Container inventory</CardTitle><CardDescription>{rows.length} reported by the container service</CardDescription></CardHeader>
    <CardContent>
      <Table>
        <TableHeader><TableRow>{containerFields.map(([key, title]) => <TableHead scope="col" key={key}>{title}</TableHead>)}</TableRow></TableHeader>
        <TableBody>
          {rows.map((row, index) => <TableRow key={index}>{containerFields.map(([key]) =>
            <TableCell key={key} className={key === "name" ? "font-medium" : "max-w-72 whitespace-normal break-words"}>
              {key === "state" || key === "health" ? <Badge variant="outline">{display(row[key])}</Badge> : key === "name" && linkNames && typeof row.name === "string" && /^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,127}$/.test(row.name)
                ? <a className="underline underline-offset-4" href={`/containers/${row.name}`}>{row.name}</a> : display(row[key])}
            </TableCell>)}</TableRow>)}
          {!rows.length && <TableRow><TableCell colSpan={containerFields.length} className="text-center text-muted-foreground">No containers reported.</TableCell></TableRow>}
        </TableBody>
      </Table>
    </CardContent>
  </Card>
}

function TerminalLink({ url }: { url: string | null }) {
  return <Card>
    <CardHeader>
      <CardTitle>{url ? "Web terminal" : "Terminal unavailable"}</CardTitle>
      <CardDescription>{url
        ? "The configured terminal opens in a new tab on its own origin."
        : "An administrator must configure a separate terminal URL to enable this link."}</CardDescription>
    </CardHeader>
    {url && <CardContent><Button asChild><a href={url} target="_blank" rel="noopener noreferrer">
      Open terminal <ExternalLink aria-hidden="true" />
    </a></Button></CardContent>}
  </Card>
}

const timeRanges = [
  ["15m", "Last 15 minutes"], ["1h", "Last hour"], ["24h", "Last 24 hours"], ["7d", "Last 7 days"],
] as const

function Logs({ container }: { container: string }) {
  const [since, setSince] = useState<string>(timeRanges[0][0])
  const [q, setSearch] = useState("")
  const [submitted, setSubmitted] = useState({ query: { container, since, q }, revision: 0 })
  const [wrap, setWrap] = useState(true)

  function apply(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setSubmitted(old => ({ query: { container, since, q }, revision: old.revision + 1 }))
  }

  return <Card className="min-w-0">
    <CardHeader><CardTitle>Container logs</CardTitle></CardHeader>
    <CardContent className="grid gap-4">
      <form className="flex flex-wrap items-end gap-3" onSubmit={apply}>
        <div className="grid gap-1.5">
          <label htmlFor="log-since" className="text-sm">Time range</label>
          <Select value={since} onValueChange={setSince}>
            <SelectTrigger id="log-since"><SelectValue /></SelectTrigger>
            <SelectContent>{timeRanges.map(([value, label]) => <SelectItem key={value} value={value}>{label}</SelectItem>)}</SelectContent>
          </Select>
        </div>
        <div className="grid flex-1 gap-1.5">
          <label htmlFor="log-search" className="text-sm">Search</label>
          <Input id="log-search" type="search" value={q} maxLength={256} onChange={event => setSearch(event.target.value)} />
        </div>
        <Button type="submit" variant="outline">Apply filters</Button>
      </form>
      <LogOutput key={submitted.revision} query={submitted.query} wrap={wrap} setWrap={setWrap} />
    </CardContent>
  </Card>
}

function LogOutput({ query, wrap, setWrap }: { query: LogQuery; wrap: boolean; setWrap: (value: boolean) => void }) {
  const [lines, setLines] = useState<string[] | null>(null)
  const [following, setFollowing] = useState(false)
  const [canFollow, setCanFollow] = useState(false)
  const [failure, setFailure] = useState<{ error: unknown } | null>(null)
  const [copyStatus, setCopyStatus] = useState("")
  const cursor = useRef<string | null>(null)
  const output = useRef<HTMLPreElement>(null)

  useEffect(() => {
    const controller = new AbortController()
    void api.logs(query, null, controller.signal).then(page => {
      if (controller.signal.aborted) return
      cursor.current = page.cursor
      setCanFollow(page.cursor !== null)
      setLines(visibleLogLines(page.lines))
    }).catch(error => {
      if (!controller.signal.aborted) setFailure({ error })
    })
    return () => controller.abort()
  }, [query])

  useEffect(() => {
    if (!following || cursor.current === null) return
    const controller = new AbortController()
    async function follow(checkpoint: string) {
      try {
        await api.follow(query, checkpoint, controller.signal, page => {
          if (controller.signal.aborted) return
          if (!page.cursor) throw new Error("The log stream did not provide a resume cursor.")
          cursor.current = page.cursor
          setLines(previous => visibleLogLines([...(previous ?? []), ...page.lines]))
        })
        if (!controller.signal.aborted) throw new Error("The log stream ended. Select Follow to resume.")
      } catch (error) {
        if (controller.signal.aborted) return
        setFailure({ error })
        setFollowing(false)
        if (accessDenied(error)) {
          setCopyStatus("")
          setLines(null)
          setCanFollow(false)
          cursor.current = null
        }
      }
    }
    void follow(cursor.current)
    return () => controller.abort()
  }, [query, following])

  useEffect(() => {
    if (following && output.current) output.current.scrollTop = output.current.scrollHeight
  }, [following, lines])

  async function copy() {
    try {
      await navigator.clipboard.writeText(lines?.join("\n") ?? "")
      setCopyStatus("Visible logs copied.")
    } catch {
      setCopyStatus("Clipboard unavailable. Select the log text to copy it manually.")
    }
  }

  return <div className="grid min-w-0 gap-3">
    <div className="flex flex-wrap items-center gap-2">
      <Badge variant="outline">{query.container}</Badge>
      <Button size="sm" variant="outline" disabled={!canFollow} onClick={() => { setFailure(null); setFollowing(!following) }}>
        {following ? "Pause" : "Follow"}
      </Button>
      <Button size="sm" variant="outline" aria-pressed={wrap} onClick={() => setWrap(!wrap)}>Wrap</Button>
      <Button size="sm" variant="outline" disabled={!lines?.length} onClick={() => void copy()}>Copy visible logs</Button>
      <span role="status" className="text-sm text-muted-foreground">{copyStatus}</span>
    </div>
    {failure && <RequestError error={failure.error} />}
    {!lines && !failure && <Skeleton aria-label="Loading logs" className="h-52 w-full" />}
    {lines && (lines.length
      ? <LogText lines={lines} wrap={wrap} output={output} />
      : <p className="text-sm text-muted-foreground">No lines matched these filters.</p>)}
    {lines && <p className="text-xs text-muted-foreground">Showing {lines.length} lines. The viewer keeps up to 500.</p>}
  </div>
}

export function LogText({ lines, wrap, output }: { lines: string[]; wrap: boolean; output?: Ref<HTMLPreElement> }) {
  return <pre ref={output} tabIndex={0} aria-label="Log output" className={`max-h-[60vh] overflow-auto rounded-md border bg-background p-3 text-xs leading-relaxed ${wrap ? "whitespace-pre-wrap break-all" : "whitespace-pre"}`}>{lines.join("\n")}</pre>
}

export function SystemPage({ route, navigate }: {
  route: { name: string | null; tab: string }
  navigate: (href: string) => void
}) {
  const { name, tab } = route
  return name ? <>
    <Button variant="link" className="justify-self-start px-0" asChild><a href="/containers">All containers</a></Button>
    <h2 className="break-all text-xl font-semibold">{name}</h2>
    <RouteTabs label="Container" active={tab} navigate={navigate} tabs={[
      { key: "overview", label: "Overview", href: `/containers/${name}` },
      { key: "logs", label: "Logs", href: `/containers/${name}/logs` },
      { key: "terminal", label: "Terminal", href: `/containers/${name}/terminal` },
    ]} />
    {tab === "logs" ? <Logs container={name} /> : <ContainerResource name={name} terminal={tab === "terminal"} />}
  </> : <ContainerResource name={null} terminal={false} />
}

function ContainerResource({ name, terminal }: { name: string | null; terminal: boolean }) {
  const [revision, refresh] = useState(0)
  const [result, setResult] = useState<{ rows: SystemRow[] } | { url: string | null } | { error: unknown } | null>(null)
  const reload = () => { setResult(null); refresh(value => value + 1) }

  useEffect(() => {
    const controller = new AbortController()
    void api.json(terminal ? "terminal" : "containers", controller.signal).then(data => {
      if (controller.signal.aborted) return
      if (terminal) {
        const url = terminalUrl(data, window.location.origin)
        const target = url ? new URL(url) : null
        if (target && name) target.searchParams.set("container", name)
        setResult({ url: target?.href ?? null })
      } else {
        const rows = systemRows(data, "containers")
        setResult({ rows: name === null ? rows : rows.filter(row => row.name === name) })
      }
    }).catch(error => {
      if (!controller.signal.aborted) setResult({ error })
    })
    return () => controller.abort()
  }, [name, revision, terminal])

  if (!result) return <Skeleton aria-label="Loading container service" className="h-64 w-full" />
  if ("error" in result) return <RequestError error={result.error} retry={reload} />
  if ("url" in result) return <TerminalLink url={result.url} />
  return <>
    <div><Button variant="outline" size="sm" onClick={reload}>Refresh inventory</Button></div>
    {name && !result.rows.length ? <Alert><AlertTitle>Container unavailable</AlertTitle><AlertDescription>The inventory did not report {name}.</AlertDescription></Alert>
      : <Containers rows={result.rows} linkNames={name === null} />}
  </>
}
