import { useMemo } from "react"
import { type Depth, type Pair } from "./api"
import { LinePlot, type PlotLine } from "./line-plot"
import { bps, colors, number, statusLabel, time } from "./model"
const compact = new Intl.NumberFormat("en-US", { notation: "compact", maximumSignificantDigits: 3 })

export function DepthChart({ data, pair, visible, stale = false }: { data: Depth; pair: Pair; visible: string[]; stale?: boolean }) {
  const lines = useMemo(() => data.venues.flatMap<PlotLine>(venue => {
    const display = (status: Depth["reference"]["status"]) =>
      status === "ok" || (data.captured && status === "stale")
    if (stale || !display(data.reference.status) || !visible.includes(venue.venue) || !display(venue.status)) return []
    const color = colors[pair.venues.findIndex(item => item.id === venue.venue) % colors.length] ?? colors[0]
    return (["bids", "asks"] as const).map(side => ({
      key: `${venue.venue}-${side}`, color, dashed: side === "bids",
      points: [...venue[side]].sort((a, b) => a.offset_bps - b.offset_bps)
        .map(point => [point.offset_bps, Math.log10(point.cumulative_size)]),
    }))
  }), [data, pair, visible, stale])

  const referenceVenue = pair.venues.find(venue => venue.id === data.reference.venue)
  const showsPoolDepth = pair.venues.some(venue => venue.kind === "amm" &&
    lines.some(line => line.key === `${venue.id}-bids`))

  return <>
    <p className="text-xs text-muted-foreground">
      {referenceVenue?.kind === "amm" ? "Reserve-ratio reference" : "Reference mid"} {number(data.reference.price)} {pair.quote} · {referenceVenue?.name ?? data.reference.venue} · {time(data.reference.source_time_ms)} · {statusLabel[data.reference.status]}
    </p>
    {data.captured && <p className="text-xs text-muted-foreground">Each pool uses its own latest captured block. Offsets share the displayed reference.</p>}
    <LinePlot label={`Cumulative depth in ${pair.base} versus reference mid`} lines={lines} centerX
      xLabel={value => bps(value)} yLabel={value => compact.format(10 ** value)} />
    {showsPoolDepth && <p className="text-xs text-muted-foreground">Pool depth uses pre-fee marginal prices along the reserve curve.</p>}
    <p className="text-xs text-muted-foreground">Offset from reference mid (bps) · cumulative size ({pair.base}, log scale) · solid ask · dashed bid</p>
    <ul className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-muted-foreground">
      {visible.map(id => {
        const venue = data.venues.find(item => item.venue === id)
        return <li key={id}>{pair.venues.find(venue => venue.id === id)?.name ?? id} · {stale ? "Stale" : statusLabel[venue?.status ?? "missing"]}
          {venue?.source_time_ms != null && ` · ${time(venue.source_time_ms)}`}</li>
      })}
    </ul>
  </>
}
