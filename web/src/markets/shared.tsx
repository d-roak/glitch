import type { ComponentProps, ReactNode } from "react"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { Badge } from "@/components/ui/badge"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { Skeleton } from "@/components/ui/skeleton"
import { Button } from "@/components/ui/button"
import type { MarketData } from "./api"
import { statusLabel, time } from "./model"

export const controlStyle = "max-w-full rounded-md border bg-background px-2.5 py-1.5 text-sm"

export function MarketLink({ href, navigate, children, ...props }: {
  href: string; navigate: (href: string) => void; children: ReactNode
} & Pick<ComponentProps<typeof Button>, "variant" | "size" | "className">) {
  return <Button asChild variant={props.variant ?? "outline"} size={props.size} className={props.className}>
    <a href={href} onClick={event => {
      if (event.button === 0 && !event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey) {
        event.preventDefault()
        navigate(href)
      }
    }}>{children}</a>
  </Button>
}

export function MarketPanel({ title, actions, children }: { title: string; actions?: ReactNode; children: ReactNode }) {
  return <Card className="min-w-0 gap-4 py-4">
    <CardHeader className="flex flex-wrap items-center justify-between gap-2 px-4">
      <CardTitle>{title}</CardTitle>{actions}
    </CardHeader>
    <CardContent className="space-y-3 px-4">{children}</CardContent>
  </Card>
}

export function MarketNotice({ error }: { error: string }) {
  return <Alert variant="destructive"><AlertTitle>Market data unavailable</AlertTitle><AlertDescription>{error}</AlertDescription></Alert>
}

export function MarketResult<T>({ result, children }: {
  result: { data: MarketData<T> | null; error: string | null }; children: (data: T, isStale: boolean) => ReactNode
}) {
  if (result.error) return <MarketNotice error={result.error} />
  const response = result.data
  if (!response) return <Skeleton className="h-24 w-full" aria-label="Loading market data" />
  return <>
    <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
      {response.mock && <Badge variant="outline">MOCK DATA</Badge>}
      {response.status !== "ok" && <Badge variant="secondary">{statusLabel[response.status]}</Badge>}
      {response.source_time_ms !== null && <span>Source {time(response.source_time_ms)}</span>}
    </div>
    {response.data !== null && children(response.data, response.status === "stale")}
  </>
}
