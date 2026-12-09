import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { Skeleton } from "@/components/ui/skeleton"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { useMarket } from "@/markets/use-market"
import { readLiveSources } from "@/lib/live-sources-api"

const venueNames: Record<string, string> = {
  binance: "Binance", coinbase: "Coinbase", hyperliquid: "Hyperliquid",
}

export function LiveSourcesPage() {
  const { data, error } = useMarket("/api/live/venues", readLiveSources)

  if (error) return <Alert variant="destructive">
    <AlertTitle>Live source status unavailable</AlertTitle>
    <AlertDescription>{error}</AlertDescription>
  </Alert>
  if (!data) return <Skeleton className="h-48 w-full" aria-label="Loading live sources" />

  return <Card className="min-w-0">
    <CardHeader>
      <div className="flex flex-wrap items-center gap-2">
        <CardTitle>WebSocket sources</CardTitle>
        {data.mock && <Badge variant="outline">MOCK DATA</Badge>}
      </div>
      <p className="text-sm text-muted-foreground">
        Read-only configuration. Connection and storage measurements require a running collector.
      </p>
    </CardHeader>
    <CardContent>
      {data.venues.length === 0 ? <p className="text-sm text-muted-foreground">No live sources configured.</p> :
        <Table aria-label="Live source configuration">
          <TableHeader>
            <TableRow>
              <TableHead>Venue</TableHead><TableHead>State</TableHead><TableHead>Instruments</TableHead>
              <TableHead>Retention limits</TableHead><TableHead>Terms</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>{data.venues.map(source => <TableRow key={source.venue}>
            <TableHead scope="row">{venueNames[source.venue] ?? source.venue}</TableHead>
            <TableCell>
              <Badge variant={source.state === "blocked" ? "destructive" : "outline"}>
                {source.state === "blocked" ? "Blocked" : "Off"}
              </Badge>
              {source.state === "blocked" && <div className="mt-1 text-xs text-muted-foreground">
                {source.blocked_reason === "adapter_unavailable" ? "Collector unavailable" : source.blocked_reason}
              </div>}
            </TableCell>
            <TableCell className="font-mono text-xs">{source.instruments.join(", ")}</TableCell>
            <TableCell className="tabular-nums">
              {source.retention_hours}h · {(source.payload_bytes_per_stream / 1048576).toLocaleString(undefined, {
                maximumFractionDigits: 2,
              })} MiB per instrument
            </TableCell>
            <TableCell>{source.requires_terms && source.venue === "binance"
              ? <a href="https://www.binance.com/en/about-legal/terms" className="underline underline-offset-4">
                Review required terms
              </a> : <span aria-label="No terms gate declared">—</span>}</TableCell>
          </TableRow>)}</TableBody>
        </Table>}
    </CardContent>
  </Card>
}
