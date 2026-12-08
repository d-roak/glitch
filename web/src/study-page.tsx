import { useEffect, useState } from "react"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Skeleton } from "@/components/ui/skeleton"
import { readLab, type RunSummary } from "@/lib/lab-api"
import { LabPage } from "./lab-page"
import { RouteTabs } from "./route-tabs"

export function StudyPage({ id, params, navigate }: {
  id: string
  params: URLSearchParams
  navigate: (href: string) => void
}) {
  const base = `/strategies/lab/${id}`
  const tab = params.get("tab") === "backtests" ? "backtests" : params.get("tab") === "code" ? "code" : "evidence"
  const standalone = id === "ledger" || id === "maker-competition"
  return <>
    <Button variant="link" className="justify-self-start px-0" asChild><a href="/strategies">All strategies</a></Button>
    <div className="flex flex-wrap items-center gap-2">
      <h2 className="text-xl font-semibold">{id === "ledger" ? "Lab ledger" : id === "maker-competition" ? "Maker competition" : `Lab run ${id}`}</h2>
      <Badge variant="outline">Read-only</Badge>
    </div>
    {!standalone && <RouteTabs label="Lab study" active={tab} navigate={navigate} tabs={[
      { key: "code", label: "Code", href: `${base}?tab=code` },
      { key: "backtests", label: "Backtests", href: `${base}?tab=backtests` },
      { key: "evidence", label: "Evidence", href: base },
    ]} />}
    {id === "ledger" ? <LabPage path="/ledger" /> : id === "maker-competition" ? <LabPage path="/maker-competition" />
      : tab === "code" ? <p className="text-sm text-muted-foreground">Editable source is unavailable for this Lab study.</p>
      : tab === "backtests" ? <LabRunComparison id={id} />
      : <LabPage path={`/run/${id}`} />}
  </>
}

function LabRunComparison({ id }: { id: string }) {
  const [runs, setRuns] = useState<RunSummary[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [primary, setPrimary] = useState(id)
  const [comparison, setComparison] = useState("")
  useEffect(() => {
    const controller = new AbortController()
    void readLab("/runs", controller.signal).then(result => {
      if (!controller.signal.aborted) setRuns(result.data?.runs ?? [])
    }).catch((failure: unknown) => {
      if (!controller.signal.aborted) setError(failure instanceof Error ? failure.message : String(failure))
    })
    return () => controller.abort()
  }, [])
  const study = runs?.find(run => run.id === id)?.study
  const related = runs?.filter(run => run.id === id || (study != null && run.study === study)) ?? []
  return <>
    {error && <Alert variant="destructive"><AlertTitle>Lab runs unavailable</AlertTitle><AlertDescription>{error}</AlertDescription></Alert>}
    {!runs && !error && <Skeleton className="h-12" />}
    {related.length > 1 && <div className="flex flex-wrap items-end gap-3">
      {(["primary", "comparison"] as const).map(slot => <div key={slot} className="grid gap-2">
        <label htmlFor={slot} className="text-sm">{slot === "primary" ? "Lab run" : "Compare with"}</label>
        <Select value={slot === "primary" ? primary : comparison} onValueChange={value => {
          if (slot === "comparison") setComparison(value)
          else { setPrimary(value); if (comparison === value) setComparison("") }
        }}>
          <SelectTrigger id={slot}><SelectValue placeholder="Select a second run" /></SelectTrigger>
          <SelectContent>{related.filter(run => slot === "primary" || run.id !== primary).map(run =>
            <SelectItem key={run.id} value={run.id}>Lab run {run.id}</SelectItem>,
          )}</SelectContent>
        </Select>
      </div>)}
      {comparison && <Button variant="ghost" onClick={() => setComparison("")}>Clear comparison</Button>}
    </div>}
    <div className={comparison ? "grid min-w-0 gap-4 xl:grid-cols-2" : "grid min-w-0 gap-4"}>
      {(comparison ? [primary, comparison] : [primary]).map(run => <section key={run} className="grid min-w-0 content-start gap-3">
        <h3 className="font-semibold">Lab run {run}</h3>
        <LabPage path={`/run/${run}`} />
      </section>)}
    </div>
  </>
}
