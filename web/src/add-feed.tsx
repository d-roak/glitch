import { useEffect, useState, type FormEvent } from "react"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, DialogTrigger } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import type { Connector, CreateFeed } from "@/lib/feeds-api"

export function AddFeed({ connectors, create, testEndpoint }: {
  connectors: () => Promise<Connector[]>
  create: (input: CreateFeed) => Promise<void>
  testEndpoint?: (input: CreateFeed) => Promise<Record<string, unknown>[]>
}) {
  const [open, setOpen] = useState(false)
  const [choices, setChoices] = useState<Connector[]>([])
  const [kind, setKind] = useState("")
  const [instrument, setInstrument] = useState("")
  const [interval, setInterval] = useState("")
  const [acceptedTerms, setAcceptedTerms] = useState(false)
  const [pending, setPending] = useState<"test" | "create" | null>(null)
  const [sample, setSample] = useState<Record<string, unknown>[] | null>(null)
  const [error, setError] = useState("")
  const connector = choices.find(choice => choice.kind === kind)
  const instrumentSchema = connector?.params_schema.properties.instrument
  const terms = connector?.terms_notice
  const canCreate = connector && instrument && interval && (!terms || acceptedTerms) && !pending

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
      const input: CreateFeed = {
        id: String(fields.get("id")), connector: connector.kind, instrument,
        interval_minutes: Number(interval), start: String(fields.get("start")),
        ...(terms && { terms_acceptance: terms.version }),
        ...(connector.params_schema.properties.endpoint && { endpoint: String(fields.get("endpoint")) }),
      }
      if (action === "test" && testEndpoint) {
        setSample(await testEndpoint(input))
      } else {
        await create(input)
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
        setAcceptedTerms(false)
        setChoices([])
        setSample(null)
        setKind("")
        setInstrument("")
        setInterval("")
        setError("")
      }
      setOpen(next)
    }}>
      <DialogTrigger asChild><Button size="sm">Add feed</Button></DialogTrigger>
      <DialogContent className="max-h-[90dvh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle>Add feed</DialogTitle>
          <DialogDescription>Create a candle feed for manual sync.</DialogDescription>
        </DialogHeader>
        <form className="grid gap-4" onChange={() => setSample(null)} onSubmit={event => void submit(event)}>
          <div className="grid gap-1.5">
            <label htmlFor="feed-connector">Connector</label>
            <Select value={kind} disabled={pending !== null || choices.length === 0} onValueChange={value => {
              setAcceptedTerms(false)
              setSample(null)
              setKind(value)
              setInstrument("")
              setInterval("")
            }}>
              <SelectTrigger id="feed-connector"><SelectValue placeholder="Choose a connector" /></SelectTrigger>
              <SelectContent>{choices.map(choice => <SelectItem key={choice.kind} value={choice.kind}>{choice.label}</SelectItem>)}</SelectContent>
            </Select>
          </div>
          {connector && (
            <>
              {connector.params_schema.properties.endpoint ? (
                <label className="grid gap-1.5">{connector.params_schema.properties.endpoint.title ?? "HTTPS endpoint"}
                  <Input name="endpoint" type="url" placeholder="https://provider.example/candles" required disabled={pending !== null} />
                  <span className="text-xs text-muted-foreground">Mock mode stores the URL and uses a simulated response. Use a public URL without credentials or query parameters.</span>
                </label>
              ) : <p className="text-sm break-all text-muted-foreground">{connector.endpoint}</p>}
              <label className="grid gap-1.5">Feed ID
                <Input name="id" placeholder="user-btc-hourly" required disabled={pending !== null} pattern={connector.params_schema.properties.id.pattern} />
                <span className="text-xs text-muted-foreground">Start with user- and use lowercase letters, digits, or hyphens.</span>
              </label>
              <div className="grid grid-cols-2 gap-3">
                <div className="grid gap-1.5">
                  <label htmlFor="feed-instrument">{instrumentSchema?.title ?? "Pair"}</label>
                  {instrumentSchema && "enum" in instrumentSchema ? (
                    <Select value={instrument} onValueChange={value => { setInstrument(value); setSample(null) }} disabled={pending !== null}>
                      <SelectTrigger id="feed-instrument"><SelectValue placeholder="Choose pair" /></SelectTrigger>
                      <SelectContent>{instrumentSchema.enum.map(value => <SelectItem key={value} value={value}>{value}</SelectItem>)}</SelectContent>
                    </Select>
                  ) : instrumentSchema && (
                    <Input id="feed-instrument" placeholder={instrumentSchema.placeholder} value={instrument} required
                      autoCapitalize="off" spellCheck={false} pattern={instrumentSchema.pattern}
                      onChange={event => setInstrument(instrumentSchema.title ? event.target.value.toLowerCase() : event.target.value.toUpperCase())} disabled={pending !== null}
                      aria-describedby={terms ? "feed-pair-hint" : undefined} />
                  )}
                  {terms && instrumentSchema && "pattern" in instrumentSchema && (
                    <span id="feed-pair-hint" className="text-xs text-muted-foreground">Use the Binance symbol without a separator.</span>
                  )}
                </div>
                <div className="grid gap-1.5">
                  <label htmlFor="feed-interval">Interval</label>
                  <Select value={interval} onValueChange={value => { setInterval(value); setSample(null) }} disabled={pending !== null}>
                    <SelectTrigger id="feed-interval"><SelectValue placeholder="Choose interval" /></SelectTrigger>
                    <SelectContent>{connector.params_schema.properties.interval_minutes.enum.map(value => <SelectItem key={value} value={String(value)}>{value}m</SelectItem>)}</SelectContent>
                  </Select>
                </div>
              </div>
              <label className="grid gap-1.5">Start date (UTC)
                <Input type="date" name="start" min={connector.params_schema.properties.start.minimum_date} required disabled={pending !== null} />
              </label>
              {terms && (
                <div className="grid gap-2 rounded-md border border-border p-3 text-sm">
                  <p>{terms.text}</p>
                  <div className="flex flex-wrap gap-x-3">
                    <a className="underline underline-offset-4" href={terms.url} target="_blank" rel="noreferrer">Dataset terms</a>
                  </div>
                  <label className="flex items-center gap-2">
                    <Checkbox checked={acceptedTerms} onCheckedChange={checked => { setAcceptedTerms(checked === true); setSample(null) }} disabled={pending !== null} />
                    I accept the terms for this feed.
                  </label>
                </div>
              )}
            </>
          )}
          {error && <p role="alert" className="text-sm text-red-300">{error}</p>}
          {sample && <section aria-label="Parsed mock sample" className="min-w-0">
            <p role="status" className="text-sm">Parsed mock sample</p>
            <pre className="max-h-32 overflow-auto rounded-md border p-2 text-xs">{JSON.stringify(sample, null, 2)}</pre>
          </section>}
          <DialogFooter>
            <Button type="submit" disabled={!canCreate}>{pending === "create" ? "Creating…" : "Create feed"}</Button>
            {testEndpoint && <Button type="submit" value="test" variant="outline" disabled={!canCreate}>{pending === "test" ? "Testing…" : "Test endpoint"}</Button>}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
