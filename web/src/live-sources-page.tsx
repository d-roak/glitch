import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { Skeleton } from "@/components/ui/skeleton"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { useMarket } from "@/markets/use-market"
import { readLiveSources, type Source } from "@/lib/live-sources-api"

const venueNames: Record<string, string> = {
  binance: "Binance", bitget: "Bitget", coinbase: "Coinbase", hyperliquid: "Hyperliquid",
}

const stateLabels: Record<Source["state"], string> = {
  disabled: "Off", connecting: "Connecting", live: "Live", degraded: "Degraded", blocked: "Blocked",
}

const reasonLabels: Record<string, string> = {
  http_418: "IP banned by venue (HTTP 418)", http_429: "Rate limited (HTTP 429)",
  http_451: "Unavailable in this region (HTTP 451)", stream_error: "Recorder failed; see server log",
}

function lastMessage(ms: number | null): string {
  return ms === null ? "no messages yet" : `last message ${new Date(ms).toLocaleTimeString()}`
}

function Activity({ source }: { source: Source }) {
  if (source.state === "disabled") return null
  const live = source.streams.filter(stream => stream.state === "live").length
  return <div className="mt-1 space-y-0.5 text-xs text-muted-foreground tabular-nums">
    {source.blocked_reason && <div>{reasonLabels[source.blocked_reason] ?? source.blocked_reason}</div>}
    <div>{live}/{source.instruments.length} streams live · {lastMessage(source.last_message_ms)}</div>
    <div>
      {source.latency_ms === null ? "latency —" : `${source.latency_ms} ms latency`}
      {" · "}{source.reconnect_count} reconnects · {source.gap_count} gaps
    </div>
  </div>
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
        Public market streams recorded to the rolling archive. Latency is receipt time minus venue time.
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
              <Badge variant={source.state === "blocked" ? "destructive"
                : source.state === "live" ? "default" : "outline"}>
                {stateLabels[source.state]}
              </Badge>
              <Activity source={source} />
            </TableCell>
            <TableCell className="font-mono text-xs">{source.instruments.join(", ")}</TableCell>
            <TableCell className="tabular-nums">
              {source.retention_hours}h · {(source.payload_bytes_per_stream / 1048576).toLocaleString(undefined, {
                maximumFractionDigits: 2,
              })} MiB per instrument
            </TableCell>
            <TableCell>{source.requires_terms && source.terms_accepted
              ? <span>Accepted</span>
              : source.requires_terms
              ? <a href="https://www.binance.com/en/about-legal/terms" className="underline underline-offset-4">
                Review required terms
              </a> : <span aria-label="No terms gate declared">—</span>}</TableCell>
          </TableRow>)}</TableBody>
        </Table>}
    </CardContent>
  </Card>
}
