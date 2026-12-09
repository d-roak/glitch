import { useState } from "react"
import { AssetClassFilter } from "@/asset-class-filter"
import { matchesAssetClass, type AssetClassSelection } from "@/lib/asset-class"
import { ArrowUpRight, ChartCandlestick, GitCompareArrows } from "lucide-react"
import { Badge } from "@/components/ui/badge"
import { Skeleton } from "@/components/ui/skeleton"
import { getCatalog, marketPath, type Pair } from "./api"
import { Comparison } from "./comparison"
import { VenueMarket } from "./venue"
import { controlStyle, MarketLink, MarketNotice, MarketPanel } from "./shared"
import { venueKinds } from "./model"
import { AssetHeadlines } from "./news-page"
import { useMarket } from "./use-market"

export function MarketsPage({ route, navigate }: {
  route: { pair?: string; venue?: string }; navigate: (href: string) => void
}) {
  const { data, error } = useMarket("/api/markets", getCatalog, 15000)
  const [assetClass, setAssetClass] = useState<AssetClassSelection>("all")
  const pairs = data?.pairs.filter(pair => matchesAssetClass(pair.class, assetClass)) ?? []
  const pair = data?.pairs.find(pair => pair.id === route.pair)
  const venue = pair?.venues.find(venue => venue.id === route.venue)
  const archiveOnly = Boolean(pair?.venues.every(item => item.archives))
  return <div className="grid min-w-0 gap-4">
    <div className="flex flex-wrap items-start justify-between gap-4">
      <div className="min-w-0 space-y-1">
        <div className="flex flex-wrap items-center gap-2">
          {route.pair && <h2 className="break-all text-2xl font-semibold tracking-tight">{pair?.label ?? route.pair}</h2>}
          {pair?.class === "rwa" && <Badge variant="outline">RWA</Badge>}
          {venue && <Badge variant="secondary">{venueKinds[venue.kind]}</Badge>}
          {data?.mock && <Badge variant="outline">MOCK DATA</Badge>}
        </div>
        <p className="text-sm text-muted-foreground">{venue ? `${venue.name} · ${venue.instrument} · ${venue.symbol} · ${venue.nativeQuote}` : archiveOnly ? "Historical datasets" : pair ? "Cross-venue quotes and liquidity" : "Compare quotes and liquidity across venues, or inspect a single market."}</p>
      </div>
      {!route.pair && <AssetClassFilter value={assetClass} onChange={setAssetClass} />}
      {route.pair && <MarketLink href={marketPath()} navigate={navigate} size="sm">All markets</MarketLink>}
    </div>
    {error ? <MarketNotice error={error} /> : !data ? <Skeleton className="h-48 w-full" aria-label="Loading markets" />
      : !route.pair ? <div className="grid gap-3 md:grid-cols-2 2xl:grid-cols-3">
        {!pairs.length && <p className="text-sm text-muted-foreground">{data.disabled ? "Market data sources are not enabled." : "No markets available."}</p>}
        {pairs.map(pair => <MarketPanel key={pair.id} title={pair.label}
          actions={<MarketLink href={marketPath(pair.id)} navigate={navigate} size="sm">
            {pair.venues.every(venue => venue.archives) ? "View market" : <><GitCompareArrows />Compare</>}<ArrowUpRight />
          </MarketLink>}>
          <div className="flex flex-wrap gap-2">{pair.class === "rwa" && <Badge variant="outline">RWA</Badge>}{pair.venues.map(venue =>
            <MarketLink key={venue.id} href={marketPath(pair.id, venue.id)} navigate={navigate} variant="secondary" size="sm">
              {venue.name} <span className="text-xs text-muted-foreground">{venueKinds[venue.kind]}</span>
            </MarketLink>)}</div>
        </MarketPanel>)}
      </div>
      : !pair || (route.venue && !venue) ? <MarketNotice error="This market or venue is absent from the catalog." />
      : <>
        <MarketNavigation pair={pair} pairs={data.pairs} venueId={venue?.id} navigate={navigate} />
        {(venue?.archives || archiveOnly) ? <MarketPanel title="Archive datasets">
          <div className="flex flex-wrap gap-2">{(venue?.archives ?? pair.venues.flatMap(item => item.archives ?? [])).map(id =>
            <MarketLink key={id} href={`/data/archive/${id}`} navigate={navigate} size="sm">{id}</MarketLink>)}</div>
        </MarketPanel> : venue ? <VenueMarket key={marketPath(pair.id, venue.id)} pair={pair} venue={venue} />
          : <Comparison key={pair.id} pair={pair} assumption={data.comparison} navigate={navigate} />}
        <AssetHeadlines asset={pair.base} assetClass={pair.class} />
      </>}
  </div>
}

function MarketNavigation({ pair, pairs, venueId, navigate }: {
  pair: Pair; pairs: Pair[]; venueId?: string; navigate: (href: string) => void
}) {
  return <nav aria-label="Market views" className="flex flex-wrap gap-2 border-b pb-3">
    <select aria-label="Market pair" className={controlStyle} value={pair.id}
      onChange={event => navigate(marketPath(event.target.value))}>
      {pairs.map(pair => <option key={pair.id} value={pair.id}>{pair.label}</option>)}
    </select>
    <MarketLink href={marketPath(pair.id)} navigate={navigate} variant={venueId ? "outline" : "secondary"} size="sm">
      <GitCompareArrows />{pair.venues.every(item => item.archives) ? "Overview" : "Cross-venue"}
    </MarketLink>
    <select aria-label="Inspect venue" className={controlStyle} value={venueId ?? ""}
      onChange={event => navigate(marketPath(pair.id, event.target.value))}>
      <option value="">All venues</option>
      {pair.venues.map(venue => <option key={venue.id} value={venue.id}>{venue.name}</option>)}
    </select>
    {venueId && <ChartCandlestick className="size-4 self-center text-muted-foreground" aria-hidden />}
  </nav>
}
