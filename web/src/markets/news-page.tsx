import { ArrowUpRight } from "lucide-react"
import { Alert, AlertDescription } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { Input } from "@/components/ui/input"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Skeleton } from "@/components/ui/skeleton"
import { formatAge, formatUtc, statusLabel } from "@/lib/feed-format"
import { useMarket } from "./use-market"

interface Article {
  title: string
  link: string
  source: string
  published: number
  author: string
  excerpt: string
  assets: string[]
  companies: string[]
}

interface Source {
  id: string
  name: string
  status: string
  last_fetch: number | null
  error: string | null
}

interface News {
  items: Article[]
  sources: Source[]
  mock: boolean
  assets: string[]
  companies: string[]
  next_before: string | null
  as_of: number
}

async function getNews(path: string, signal: AbortSignal): Promise<News> {
  const response = await fetch(path, { signal })
  if (!response.ok) throw new Error(`News request failed (${response.status}).`)
  return response.json()
}

function articleUrl(link: string) {
  try {
    const url = new URL(link)
    return url.protocol === "https:" && !url.username && !url.password ? url.href : undefined
  } catch {
    return undefined
  }
}

function Headlines({ items, sources, now }: { items: Article[]; sources: Source[]; now: number }) {
  return <ul className="divide-y">
    {items.map(item => {
      const href = articleUrl(item.link)
      return <li key={item.link} className="space-y-2 py-4 first:pt-0 last:pb-0">
        <p className="text-xs text-muted-foreground">
          {sources.find(source => source.id === item.source)?.name ?? item.source}
          {" · "}<time dateTime={new Date(item.published).toISOString()} title={formatUtc(item.published)}>
            {formatAge(Math.max(0, now - item.published) / 1000)}
          </time>
          {item.author && ` · ${item.author}`}
        </p>
        <h3 className="font-medium">
          {href ? <a href={href} target="_blank" rel="noopener noreferrer" className="break-words hover:underline">
            {item.title} <ArrowUpRight className="inline size-3" aria-hidden="true" />
          </a> : item.title}
        </h3>
        {item.excerpt && <p className="break-words text-sm text-muted-foreground">{item.excerpt}</p>}
        <div className="flex flex-wrap gap-1">
          {[...item.assets, ...item.companies].map(tag => <Badge key={tag} variant="secondary">{tag}</Badge>)}
        </div>
      </li>
    })}
  </ul>
}

function Filter({ label, value, options, change }: {
  label: string
  value: string
  options: [string, string][]
  change: (value: string) => void
}) {
  return <Select value={value || "all"} onValueChange={value => change(value === "all" ? "" : value)}>
    <SelectTrigger aria-label={label}><SelectValue placeholder={label} /></SelectTrigger>
    <SelectContent>
      <SelectItem value="all">{`All ${label === "Company" ? "companies" : label.toLowerCase() + "s"}`}</SelectItem>
      {options.map(([id, name]) => <SelectItem key={id} value={id}>{name}</SelectItem>)}
    </SelectContent>
  </Select>
}

export function NewsPage({ params, navigate }: { params: URLSearchParams; navigate: (href: string) => void }) {
  const { data, error } = useMarket(`/api/news?${params}`, getNews, 60_000)
  const { data: filterData } = useMarket("/api/news", getNews, 60_000)
  function change(key: string, value: string) {
    const next = new URLSearchParams(params)
    if (key !== "before") next.delete("before")
    if (value) next.set(key, value)
    else next.delete(key)
    navigate(next.size ? `/markets/news?${next}` : "/markets/news")
  }
  return <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_20rem]">
    <Card>
      <CardHeader>
        <CardTitle className="flex items-center gap-2">Headlines {data?.mock && <Badge variant="outline">MOCK</Badge>}</CardTitle>
        <form className="flex flex-wrap gap-2" onSubmit={event => {
          event.preventDefault()
          const value = new FormData(event.currentTarget).get("q")
          change("q", typeof value === "string" ? value.trim() : "")
        }}>
          <Input className="min-w-40 flex-1" aria-label="Search news" name="q" maxLength={60}
            key={params.get("q") ?? ""} defaultValue={params.get("q") ?? ""} placeholder="Search headlines and excerpts" />
          <Button type="submit" variant="outline">Search</Button>
        </form>
        <div className="flex flex-wrap gap-2">
          <Filter label="Asset" value={params.get("asset") ?? ""} options={filterData?.assets.map(id => [id, id]) ?? []} change={value => change("asset", value)} />
          <Filter label="Company" value={params.get("company") ?? ""} options={filterData?.companies.map(id => [id, id.charAt(0).toUpperCase() + id.slice(1)]) ?? []} change={value => change("company", value)} />
          <Filter label="Source" value={params.get("source") ?? ""} options={filterData?.sources.map(({ id, name }) => [id, name]) ?? []} change={value => change("source", value)} />
        </div>
      </CardHeader>
      <CardContent className="grid gap-4">
        {error ? <Alert variant="destructive"><AlertDescription>{error}</AlertDescription></Alert>
          : !data ? <Skeleton className="h-48 w-full" aria-label="Loading news" />
          : data.items.length ? <Headlines items={data.items} sources={data.sources} now={data.as_of} />
          : <p className="text-sm text-muted-foreground">{data.sources.length ? "No matching headlines." : "No news sources configured."}</p>}
        {(data?.next_before || params.has("before")) && <div className="flex gap-2">
          {params.has("before") && <Button variant="outline" onClick={() => change("before", "")}>Newest headlines</Button>}
          {data?.next_before && <Button variant="outline" onClick={() => change("before", data.next_before ?? "")}>Older headlines</Button>}
        </div>}
      </CardContent>
    </Card>
    <Card className="self-start">
      <CardHeader><CardTitle>Source health</CardTitle></CardHeader>
      <CardContent>
        {!filterData ? <p className="text-sm text-muted-foreground">Source health unavailable.</p>
          : !filterData.sources.length ? <p className="text-sm text-muted-foreground">No sources configured.</p>
          : <ul className="divide-y">{filterData.sources.map(source => <li key={source.id} className="space-y-1 py-3 first:pt-0 last:pb-0">
            <div className="flex flex-wrap items-center justify-between gap-2 text-sm"><span>{source.name}</span>
              <Badge variant={source.error ? "destructive" : "outline"}>{statusLabel(source.status)}</Badge>
            </div>
            {source.last_fetch !== null && <p className="text-xs text-muted-foreground">Last checked {formatUtc(source.last_fetch)}</p>}
            {source.error && <p className="text-sm text-destructive">{source.error}</p>}
          </li>)}</ul>}
      </CardContent>
    </Card>
  </div>
}

export function AssetHeadlines({ asset, assetClass }: { asset: string; assetClass?: string }) {
  // Select only the crypto aliases supported by the server.
  const path = assetClass !== "rwa" && ["BTC", "ETH", "SOL", "HYPE"].includes(asset)
    ? `/api/news?asset=${asset}` : null
  const { data } = useMarket(path, getNews, 60_000)
  if (!data?.items.length) return null
  return <Card>
    <CardHeader><CardTitle className="flex items-center gap-2">{asset} headlines
      {data.mock && <Badge variant="outline">MOCK</Badge>}
    </CardTitle></CardHeader>
    <CardContent className="space-y-3">
      <Headlines items={data.items.slice(0, 3)} sources={data.sources} now={data.as_of} />
      <Button variant="outline" size="sm" asChild><a href={`/markets/news?asset=${asset}`}>More {asset} headlines</a></Button>
    </CardContent>
  </Card>
}
