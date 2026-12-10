import { useEffect, useState, type FormEvent } from "react"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, DialogTrigger } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import type { Connector, CreateFeed, RestSettings } from "@/lib/feeds-api"

const restFields = [
  ["path_template", "URL path template"], ["rows", "Rows pointer"], ["time", "Time pointer"],
  ["open", "Open pointer"], ["high", "High pointer"], ["low", "Low pointer"],
  ["close", "Close pointer"], ["volume", "Volume pointer"],
] as const

export function AddFeed({ connectors, create, testEndpoint }: {
  connectors: () => Promise<Connector[]>
  create: (input: CreateFeed[]) => Promise<void>
  testEndpoint?: (input: CreateFeed) => Promise<Record<string, unknown>[]>
}) {
  const [open, setOpen] = useState(false)
  const [choices, setChoices] = useState<Connector[]>([])
  const [kind, setKind] = useState("")
  const [instrument, setInstrument] = useState("")
  const [listedInstruments, setListedInstruments] = useState<string[]>([])
  const [intervals, setIntervals] = useState<number[]>([])
  const [keepFresh, setKeepFresh] = useState(false)
  const [acceptedTerms, setAcceptedTerms] = useState(false)
  const [pending, setPending] = useState<"test" | "create" | null>(null)
  const [sample, setSample] = useState<Record<string, unknown>[] | null>(null)
  const [error, setError] = useState("")
  const connector = choices.find(choice => choice.kind === kind)
  const instrumentSchema = connector?.params_schema.properties.instrument
  const terms = connector?.terms_notice
  const restSchema = connector?.params_schema.properties.rest_settings?.properties
  const monthlyFunding = connector?.kind === "binance_usd_m_funding"
  const instruments = instrumentSchema && "enum" in instrumentSchema
    ? instrumentSchema.enum.filter(value => listedInstruments.includes(value))
    : instrument.trim() ? instrument.split(",").map(value => value.trim()) : []
  const orderedIntervals = [...intervals].sort((a, b) => a - b)
  const count = instruments.length * orderedIntervals.length
  const canCreate = connector && count > 0 && count <= 16 && (!terms || acceptedTerms) && !pending

  function toggle<T>(values: T[], value: T, checked: boolean | "indeterminate") {
    setSample(null)
    return checked === true ? [...values, value] : values.filter(existing => existing !== value)
  }

  useEffect(() => {
    if (!open) return
    let cancelled = false
    void connectors().then(items => {
      if (!cancelled) {
        setChoices(items)
        if (items.length === 0) setError("No connectors available.")
      }
    }).catch((failure: unknown) => {
      if (!cancelled) setError(failure instanceof Error ? failure.message : String(failure))
    })
    return () => { cancelled = true }
  }, [open, connectors])

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (!canCreate) return
    const fields = new FormData(event.currentTarget)
    const action = (event.nativeEvent as SubmitEvent).submitter?.getAttribute("value") === "test" ? "test" : "create"
    setPending(action)
    setSample(null)
    setError("")
    try {
      if (new Set(instruments).size !== instruments.length) {
        throw new Error("Enter each pair or pool once.")
      }
      if (instrumentSchema && "pattern" in instrumentSchema) {
        const pattern = new RegExp(instrumentSchema.pattern)
        if (!instruments.every(value => pattern.test(value))) {
          throw new Error("Check the format of each pair or pool.")
        }
      }
      const start = String(fields.get("start"))
      if (monthlyFunding && !start.endsWith("-01")) {
        throw new Error("Choose the first UTC day of a month for the funding archive.")
      }
      const id = String(fields.get("id"))
      if (count > 1 && id.length + String(count).length + 1 > 80) {
        throw new Error("Shorten the feed ID to leave room for the numbered suffixes.")
      }
      const rest_settings = restSchema ? {
        path_template: String(fields.get("path_template")),
        rows: String(fields.get("rows")),
        time: String(fields.get("time")),
        open: String(fields.get("open")),
        high: String(fields.get("high")),
        low: String(fields.get("low")),
        close: String(fields.get("close")),
        volume: String(fields.get("volume")),
        pagination: fields.get("pagination") === "offset" ? "offset" : "none",
      } satisfies RestSettings : undefined
      const authRef = fields.get("auth_ref")
      const inputs = instruments.flatMap(instrument => orderedIntervals.map(interval_minutes => ({
        connector: connector.kind, instrument, interval_minutes, start,
        ...(typeof authRef === "string" && authRef && { auth_ref: authRef }),
        ...(keepFresh && { keep_fresh: true }),
        ...(rest_settings && { rest_settings }),
        ...(terms && { terms_acceptance: terms.version }),
        ...(connector.params_schema.properties.endpoint && { endpoint: String(fields.get("endpoint")) }),
      }))).map((input, index): CreateFeed => ({
        ...input, id: count === 1 ? id : `${id}-${index + 1}`,
      }))
      if (action === "test" && testEndpoint) {
        const [first] = inputs
        if (first) setSample(await testEndpoint(first))
      } else {
        await create(inputs)
        setOpen(false)
      }
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure))
    } finally {
      setPending(null)
    }
  }

  return (
    <Dialog open={open} onOpenChange={next => {
      if (pending) return
      if (next) {
        setKeepFresh(false)
        setAcceptedTerms(false)
        setChoices([])
        setSample(null)
        setKind("")
        setInstrument("")
        setListedInstruments([])
        setIntervals([])
        setError("")
      }
      setOpen(next)
    }}>
      <DialogTrigger asChild><Button size="sm">Add feed</Button></DialogTrigger>
      <DialogContent className="max-h-[90dvh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle>Add feed</DialogTitle>
          <DialogDescription>Create one feed for each selected pair and interval combination.</DialogDescription>
        </DialogHeader>
        <form className="grid gap-4" onChange={() => setSample(null)} onSubmit={event => void submit(event)}>
          <div className="grid gap-1.5">
            <label htmlFor="feed-connector">Connector</label>
            <Select value={kind} disabled={pending !== null || choices.length === 0} onValueChange={value => {
              setKeepFresh(false)
              setAcceptedTerms(false)
              setSample(null)
              setKind(value)
              setInstrument("")
              setListedInstruments([])
              setIntervals([])
            }}>
              <SelectTrigger id="feed-connector"><SelectValue placeholder="Choose a connector" /></SelectTrigger>
              <SelectContent>{choices.map(choice => <SelectItem key={choice.kind} value={choice.kind}>{choice.label}</SelectItem>)}</SelectContent>
            </Select>
          </div>
          {connector && (
            <>
              {connector.params_schema.properties.endpoint ? (
                <label className="grid gap-1.5">{connector.params_schema.properties.endpoint.title ?? "HTTPS endpoint"}
                  <Input name="endpoint" type="url" placeholder={restSchema ? "https://provider.example" : "https://provider.example/subgraph"} required disabled={pending !== null} />
                  <span className="text-xs text-muted-foreground">Mock mode stores the URL and uses a simulated response. Use a public URL without credentials or query parameters.</span>
                </label>
              ) : <p className="text-sm break-all text-muted-foreground">{connector.endpoint}</p>}
              {connector.params_schema.properties.auth_ref && <label className="grid gap-1.5">Auth reference (optional)
                <Input name="auth_ref" placeholder="GLITCH_FEED_AUTH" pattern={connector.params_schema.properties.auth_ref.pattern} maxLength={64} disabled={pending !== null} />
                <span className="text-xs text-muted-foreground">Enter the reference name only. Mock requests use fixtures.</span>
              </label>}
              {restSchema && <fieldset className="grid gap-2 rounded-md border p-3">
                <legend>REST response format</legend>
                <label className="grid gap-1">Pagination
                  <select name="pagination" defaultValue={restSchema.pagination.default} disabled={pending !== null} className="rounded-md border bg-background p-2">
                    <option value="none">Single response</option>
                    <option value="offset">Offset and limit</option>
                  </select>
                </label>
                <p className="text-xs text-muted-foreground">
                  Use {"{symbol}, {interval}, {start_ms}, and {end_ms}"} in the template. For offset pagination add {"{offset} and {limit}"}.
                  Leave the rows pointer empty for a top-level array. Time values are Unix milliseconds.
                </p>
                <div className="grid grid-cols-2 gap-2">
                  {restFields.map(([name, label]) => <label key={name}
                    className={name === "path_template" ? "col-span-2 grid gap-1" : "grid gap-1"}>{label}
                    <Input name={name} defaultValue={restSchema[name].default} required={name !== "rows"} disabled={pending !== null} spellCheck={false} />
                  </label>)}
                </div>
              </fieldset>}
              <label className="grid gap-1.5">Feed ID
                <Input name="id" placeholder="user-btc-hourly" required disabled={pending !== null} pattern={connector.params_schema.properties.id.pattern} />
                <span className="text-xs text-muted-foreground">Start with user- and use lowercase letters, digits, or hyphens.</span>
              </label>
              <div className="grid grid-cols-2 gap-3">
                <fieldset className="grid content-start gap-1.5">
                  <legend>{instrumentSchema?.title === "Pool address" ? "Pool addresses" : "Pairs"}</legend>
                  {instrumentSchema && "enum" in instrumentSchema ? (
                    instrumentSchema.enum.map(value => (
                      <label key={value} className="flex items-center gap-2">
                        <Checkbox checked={listedInstruments.includes(value)} disabled={pending !== null}
                          onCheckedChange={checked => setListedInstruments(toggle(listedInstruments, value, checked))} />
                        {value}
                      </label>
                    ))
                  ) : instrumentSchema && (
                    <>
                      <Input aria-label={instrumentSchema.title === "Pool address" ? "Pool addresses" : "Pairs"}
                        aria-describedby="feed-pair-hint" placeholder={instrumentSchema.placeholder} value={instrument} required
                        autoCapitalize="off" spellCheck={false}
                        onChange={event => setInstrument(instrumentSchema.title ? event.target.value.toLowerCase() : event.target.value.toUpperCase())} disabled={pending !== null} />
                      <span id="feed-pair-hint" className="text-xs text-muted-foreground">
                        Separate entries with commas.{terms && " Use Binance symbols without separators."}
                      </span>
                    </>
                  )}
                </fieldset>
                <fieldset className="grid content-start gap-1.5">
                  <legend>Intervals</legend>
                  {connector.params_schema.properties.interval_minutes.enum.map(value => (
                    <label key={value} className="flex items-center gap-2">
                      <Checkbox checked={intervals.includes(value)} disabled={pending !== null}
                        onCheckedChange={checked => setIntervals(toggle(intervals, value, checked))} />
                      {monthlyFunding ? "Hourly coverage" : `${value}m`}
                    </label>
                  ))}
                </fieldset>
              </div>
              {count > 16 ? <p role="status" className="text-sm">Select up to 16 combinations.</p>
                : count > 1 && <p role="status" className="text-sm">{count} feeds will use ID suffixes -1 through -{count}.</p>}
              <label className="grid gap-1.5">Start date (UTC)
                <Input type="date" name="start" min={connector.params_schema.properties.start.minimum_date} required disabled={pending !== null} />
              </label>
              {monthlyFunding && <p className="text-sm text-muted-foreground">Start on the first day of a month. Sync a completed UTC calendar month.</p>}
              {connector.params_schema.properties.keep_fresh && (
                <label className="flex items-center gap-2">
                  <Checkbox checked={keepFresh} onCheckedChange={checked => setKeepFresh(checked === true)} disabled={pending !== null} />
                  Keep fresh in mock mode
                </label>
              )}
              {terms && (
                <div className="grid gap-2 rounded-md border border-border p-3 text-sm">
                  <p>{terms.text}</p>
                  <div className="flex flex-wrap gap-x-3">
                    <a className="underline underline-offset-4" href={terms.url} target="_blank" rel="noreferrer">Dataset terms</a>
                  </div>
                  <label className="flex items-center gap-2">
                    <Checkbox checked={acceptedTerms} onCheckedChange={checked => { setAcceptedTerms(checked === true); setSample(null) }} disabled={pending !== null} />
                    I accept the terms for these feeds.
                  </label>
                </div>
              )}
            </>
          )}
          {error && <p role="alert" className="text-sm text-danger-text">{error}</p>}
          {sample && <section aria-label="Parsed mock sample" className="min-w-0">
            <p role="status" className="text-sm">Parsed mock sample</p>
            <pre className="max-h-32 overflow-auto rounded-md border p-2 text-xs">{JSON.stringify(sample, null, 2)}</pre>
          </section>}
          <DialogFooter>
            <Button type="submit" disabled={!canCreate}>{pending === "create" ? "Creating…" : count > 1 ? `Create ${count} feeds` : "Create feed"}</Button>
            {testEndpoint && <Button type="submit" value="test" variant="outline" disabled={!canCreate}>{pending === "test" ? "Testing…" : count > 1 ? "Test first feed" : "Test endpoint"}</Button>}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
