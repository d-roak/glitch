import { useEffect, useState, type FormEvent } from "react"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle, DialogTrigger } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import type { Connector, CreateFeed } from "@/lib/feeds-api"

export function AddFeed({ connectors, create }: {
  connectors: () => Promise<Connector[]>
  create: (input: CreateFeed) => Promise<void>
}) {
  const [open, setOpen] = useState(false)
  const [choices, setChoices] = useState<Connector[]>([])
  const [kind, setKind] = useState("")
  const [instrument, setInstrument] = useState("")
  const [interval, setInterval] = useState("")
  const [acceptedTerms, setAcceptedTerms] = useState(false)
  const [pending, setPending] = useState(false)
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
    setPending(true)
    setError("")
    try {
      await create({
        id: String(fields.get("id")), connector: connector.kind, instrument,
        interval_minutes: Number(interval), start: String(fields.get("start")),
        ...(terms && { terms_acceptance: terms.version }),
      })
      setOpen(false)
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure))
    } finally {
      setPending(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={next => {
      if (pending) return
      if (next) {
        setAcceptedTerms(false)
        setChoices([])
        setKind("")
        setInstrument("")
        setInterval("")
        setError("")
      }
      setOpen(next)
    }}>
      <DialogTrigger asChild><Button size="sm">Add feed</Button></DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Add feed</DialogTitle>
          <DialogDescription>Create a candle feed for manual sync.</DialogDescription>
        </DialogHeader>
        <form className="grid gap-4" onSubmit={event => void submit(event)}>
          <div className="grid gap-1.5">
            <label htmlFor="feed-connector">Connector</label>
            <Select value={kind} disabled={pending || choices.length === 0} onValueChange={value => {
              setAcceptedTerms(false)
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
              <p className="text-sm break-all text-muted-foreground">{connector.endpoint}</p>
              <label className="grid gap-1.5">Feed ID
                <Input name="id" placeholder="user-btc-hourly" required disabled={pending} pattern={connector.params_schema.properties.id.pattern} />
                <span className="text-xs text-muted-foreground">Start with user- and use lowercase letters, digits, or hyphens.</span>
              </label>
              <div className="grid grid-cols-2 gap-3">
                <div className="grid gap-1.5">
                  <label htmlFor="feed-instrument">Pair</label>
                  {instrumentSchema && "enum" in instrumentSchema ? (
                    <Select value={instrument} onValueChange={setInstrument} disabled={pending}>
                      <SelectTrigger id="feed-instrument"><SelectValue placeholder="Choose pair" /></SelectTrigger>
                      <SelectContent>{instrumentSchema.enum.map(value => <SelectItem key={value} value={value}>{value}</SelectItem>)}</SelectContent>
                    </Select>
                  ) : instrumentSchema && (
                    <Input id="feed-instrument" placeholder="ETHUSDT" value={instrument} required
                      autoCapitalize="characters" spellCheck={false} pattern={instrumentSchema.pattern}
                      onChange={event => setInstrument(event.target.value.toUpperCase())} disabled={pending}
                      aria-describedby="feed-pair-hint" />
                  )}
                  {instrumentSchema && "pattern" in instrumentSchema && (
                    <span id="feed-pair-hint" className="text-xs text-muted-foreground">Use the Binance symbol without a separator.</span>
                  )}
                </div>
                <div className="grid gap-1.5">
                  <label htmlFor="feed-interval">Interval</label>
                  <Select value={interval} onValueChange={setInterval} disabled={pending}>
                    <SelectTrigger id="feed-interval"><SelectValue placeholder="Choose interval" /></SelectTrigger>
                    <SelectContent>{connector.params_schema.properties.interval_minutes.enum.map(value => <SelectItem key={value} value={String(value)}>{value}m</SelectItem>)}</SelectContent>
                  </Select>
                </div>
              </div>
              <label className="grid gap-1.5">Start date (UTC)
                <Input type="date" name="start" min={connector.params_schema.properties.start.minimum_date} required disabled={pending} />
              </label>
              {terms && (
                <div className="grid gap-2 rounded-md border border-border p-3 text-sm">
                  <p>{terms.text}</p>
                  <div className="flex flex-wrap gap-x-3">
                    <a className="underline underline-offset-4" href={terms.url} target="_blank" rel="noreferrer">Dataset terms</a>
                  </div>
                  <label className="flex items-center gap-2">
                    <Checkbox checked={acceptedTerms} onCheckedChange={checked => setAcceptedTerms(checked === true)} disabled={pending} />
                    I accept the terms for this feed.
                  </label>
                </div>
              )}
            </>
          )}
          {error && <p role="alert" className="text-sm text-red-300">{error}</p>}
          <DialogFooter><Button type="submit" disabled={!canCreate}>{pending ? "Creating…" : "Create feed"}</Button></DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
