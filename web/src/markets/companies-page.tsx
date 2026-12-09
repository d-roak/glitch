import { useEffect, useState } from "react"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Skeleton } from "@/components/ui/skeleton"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { marketPath } from "./api"

const base = "/markets/companies"
const kinds = {
  exchange: "Exchange",
  stablecoin_issuer: "Stablecoin issuer",
  custodian: "Custodian",
  miner: "Miner",
  protocol_or_foundation: "Protocol or foundation",
  market_maker: "Market maker",
  fund_or_treasury_company: "Fund or treasury company",
  infrastructure: "Infrastructure",
  other: "Other",
}

type Fact<T = string> = { value: T; source: string; checked: string }
type Summary = { id: string; name: Fact; type: Fact<keyof typeof kinds>; notes: Fact }
type Link = Fact<{ pair: string; venue: string }>
type Profile = Summary & {
  jurisdiction: Fact; website: Fact; aliases: Fact[]; tokens: Fact[]
  equity_identifier?: Fact; related_markets: Link[]
}
type Article = { title: string; link: string; published: number; source: string }
type List = { mock: boolean; companies: Summary[]; enabled: boolean }
type Detail = { mock: boolean; company: Profile; recent_news: Article[] | null }

function ExternalLink({ url, label }: { url: string; label: string }) {
  // News links are external input and may come from a separately configured feed.
  if (!/^https:\/\//i.test(url)) return <>{label}</>
  return <a className="underline underline-offset-4" href={url} target="_blank" rel="noopener noreferrer">{label}</a>
}

function FactTable({ rows }: { rows: { label: string; fact: Fact; website?: boolean }[] }) {
  return <Table>
    <TableHeader><TableRow><TableHead>Field</TableHead><TableHead>Value</TableHead><TableHead>Source</TableHead><TableHead>Last checked (UTC)</TableHead></TableRow></TableHeader>
    <TableBody>{rows.map(({ label, fact, website }) => <TableRow key={label + fact.value}>
      <TableCell>{label}</TableCell>
      <TableCell className="whitespace-normal">{website ? <ExternalLink url={fact.value} label={fact.value} /> : fact.value}</TableCell>
      <TableCell><ExternalLink url={fact.source} label="Source" /></TableCell>
      <TableCell>{fact.checked}</TableCell>
    </TableRow>)}</TableBody>
  </Table>
}

function CompanyDetail({ company, recent_news: articles }: Detail) {
  const rows = [
    { label: "Name", fact: company.name },
    { label: "Type", fact: { ...company.type, value: kinds[company.type.value] } },
    { label: "Jurisdiction", fact: company.jurisdiction },
    { label: "Website", fact: company.website, website: true },
    ...company.tokens.map(fact => ({ label: "Crypto token", fact })),
    ...company.aliases.map(fact => ({ label: "Alias", fact })),
    ...(company.equity_identifier ? [{ label: "Equity ticker (identifier)", fact: company.equity_identifier }] : []),
    { label: "Notes", fact: company.notes },
  ]
  return <>
    <a className="w-fit text-sm underline underline-offset-4" href={base}>All companies</a>
    <Card>
      <CardHeader><CardTitle>{company.name.value}</CardTitle></CardHeader>
      <CardContent><FactTable rows={rows} /></CardContent>
    </Card>
    {company.related_markets.length > 0 && <Card>
      <CardHeader><CardTitle>Related markets</CardTitle></CardHeader>
      <CardContent><ul className="grid gap-2 text-sm">{company.related_markets.map(({ value, source, checked }) =>
        <li key={marketPath(value.pair, value.venue)} className="flex flex-wrap gap-x-3">
          <a className="underline underline-offset-4" href={marketPath(value.pair, value.venue)}>{value.pair} · {value.venue}</a>
          <ExternalLink url={source} label="Source" />
          <span className="text-muted-foreground">{checked} UTC</span>
        </li>)}</ul></CardContent>
    </Card>}
    <Card>
      <CardHeader><CardTitle>Recent news</CardTitle></CardHeader>
      <CardContent className="text-sm">{articles?.length ? <ul className="grid gap-3">
        {articles.map(article => <li key={article.link}>
          <ExternalLink url={article.link} label={article.title} />
          <p className="text-muted-foreground">{article.source} · {new Date(article.published).toISOString().slice(0, 10)} UTC</p>
        </li>)}
      </ul> : <p className="text-muted-foreground">{articles ? "No recent articles in configured sources." : "News is unavailable."}</p>}</CardContent>
    </Card>
  </>
}

export function CompaniesPage({ id }: { id: string | null }) {
  const [query, setQuery] = useState("")
  const [type, setType] = useState("all")
  const [result, setResult] = useState<{ endpoint: string; data?: List | Detail; error?: string }>()
  const filters = new URLSearchParams()
  if (query.trim()) filters.set("q", query.trim())
  if (type !== "all") filters.set("type", type)
  const endpoint = id ? `/api/companies/${id}` : `/api/companies${filters.size ? `?${filters}` : ""}`
  const current = result?.endpoint === endpoint ? result : undefined

  useEffect(() => {
    const controller = new AbortController()
    void fetch(endpoint, { signal: controller.signal }).then(async response => {
      if (!response.ok) throw new Error(response.status === 404 ? "Company not found." : "Companies request failed.")
      const data: List | Detail = await response.json()
      if (!controller.signal.aborted) setResult({ endpoint, data })
    }).catch((error: unknown) => {
      if (!controller.signal.aborted) setResult({ endpoint, error: error instanceof Error ? error.message : "Companies request failed." })
    })
    return () => controller.abort()
  }, [endpoint])

  const data = current?.data
  return <>
    {data?.mock && <div><Badge variant="outline">MOCK DATA</Badge></div>}
    {!id && <div className="flex flex-wrap gap-2">
      <Input aria-label="Search companies" placeholder="Search companies" className="max-w-sm" value={query} maxLength={120} onChange={event => setQuery(event.target.value)} />
      <Select value={type} onValueChange={setType}><SelectTrigger aria-label="Company type"><SelectValue /></SelectTrigger>
        <SelectContent><SelectItem value="all">All types</SelectItem>{Object.entries(kinds).map(([key, label]) => <SelectItem key={key} value={key}>{label}</SelectItem>)}</SelectContent>
      </Select>
    </div>}
    {!current && <Skeleton className="h-52 w-full" aria-label="Loading companies" />}
    {current?.error && <Alert variant="destructive"><AlertTitle>{current.error}</AlertTitle><AlertDescription><a className="underline" href={base}>Open the Companies directory</a></AlertDescription></Alert>}
    {data && "company" in data && <CompanyDetail {...data} />}
    {data && "companies" in data && <Card><CardContent>
      {!data.enabled ? <p className="text-sm text-muted-foreground">The Companies registry is disabled.</p>
        : data.companies.length ? <Table>
          <TableHeader><TableRow><TableHead>Company or protocol</TableHead><TableHead>Type</TableHead><TableHead>Profile</TableHead></TableRow></TableHeader>
          <TableBody>{data.companies.map(company => <TableRow key={company.id}>
            <TableCell><a className="font-medium underline underline-offset-4" href={`${base}/${company.id}`}>{company.name.value}</a></TableCell>
            <TableCell>{kinds[company.type.value]}</TableCell>
            <TableCell className="whitespace-normal text-muted-foreground">{company.notes.value}</TableCell>
          </TableRow>)}</TableBody>
        </Table> : <p role="status" className="text-sm text-muted-foreground">No companies match your filters.</p>}
    </CardContent></Card>}
  </>
}
