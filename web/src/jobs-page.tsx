import type { LegacyColumnDef as ColumnDef } from "@tanstack/react-table/legacy"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { formatUtc, isActiveJob } from "@/lib/feed-format"
import { formatPeriod } from "@/lib/feed-period"
import type { Job } from "@/lib/feeds-api"
import { Meter, StatusBadge } from "./dashboard-status"
import { DashboardTable } from "./dashboard-table"

export function JobTable({ jobs, cancel }: { jobs: Job[]; cancel?: (job: Job) => React.ReactNode }) {
  const columns: ColumnDef<Job>[] = [
    { accessorKey: "id", header: "Job", cell: ({ row }) => `#${row.original.id}` },
    { accessorKey: "feed", header: "Series" },
    { id: "kind", header: "Type", cell: ({ row }) => row.original.scheduled_bucket_end_ms == null ? "Backfill" : "Live follow" },
    { id: "period", header: "Period", cell: ({ row }) => formatPeriod(row.original.period) },
    { id: "submitted", header: "Submitted", cell: ({ row }) => formatUtc(row.original.created_at * 1000) },
    { id: "status", header: "Status", cell: ({ row }) => <StatusBadge state={row.original.state} /> },
    { id: "progress", header: "Progress", cell: ({ row: { original: job } }) => (
      <Meter label={`Progress for job ${job.id}`} caption={`${job.buckets_done} / ${job.buckets_total} buckets`}
        value={job.buckets_total ? 100 * job.buckets_done / job.buckets_total : null} />
    ) },
    { accessorKey: "error", header: "Error", cell: ({ row }) => (
      <span className="block max-w-60 whitespace-normal">{row.original.error ?? "—"}</span>
    ) },
  ]
  if (cancel) columns.push({ id: "cancel", header: "Action", cell: ({ row }) => cancel(row.original) })
  return <div className="overflow-hidden rounded-lg border"><DashboardTable data={jobs} columns={columns} empty="No jobs to show." /></div>
}

export function JobsPage({ jobs, selectedId, cancel, retry, cancelDisabledReason, cancelRunning, pending }: {
  jobs: Job[]
  selectedId: number | null
  cancel: (id: number) => void
  retry: (job: Job) => void
  cancelDisabledReason: string | null
  cancelRunning: boolean
  pending: boolean
}) {
  const active = jobs.filter(isActiveJob)
  const selected = jobs.find(job => job.id === selectedId)
  function action(job: Job) {
    if (isActiveJob(job)) {
      return <Button size="sm" variant="destructive" aria-label={`Cancel job ${job.id}`}
        disabled={pending || cancelDisabledReason !== null || job.cancel_requested || (job.state === "running" && !cancelRunning)}
        onClick={() => cancel(job.id)}>{job.cancel_requested ? "Cancelling…" : "Cancel"}</Button>
    }
    if (job.scheduled_bucket_end_ms == null && (job.state === "failed" || job.state === "cancelled")) {
      return <Button size="sm" variant="outline" disabled={pending} onClick={() => retry(job)}>Retry</Button>
    }
  }

  if (selectedId !== null) {
    return (
      <Card>
        <CardHeader><CardTitle className="text-lg">Job #{selectedId}</CardTitle></CardHeader>
        <CardContent className="space-y-3">
          {selected ? <>
            {cancelDisabledReason && isActiveJob(selected) && <p className="text-xs text-muted-foreground">{cancelDisabledReason}</p>}
            <JobTable jobs={[selected]} cancel={action} />
          </> : <p className="text-sm text-muted-foreground">Job #{selectedId} is unavailable in the active and recent jobs list.</p>}
          <Button variant="outline" asChild><a href="/data/jobs">All jobs</a></Button>
        </CardContent>
      </Card>
    )
  }
  return (
    <Card>
      <CardHeader><CardTitle className="text-lg">Data jobs</CardTitle></CardHeader>
      <CardContent>
        <Tabs defaultValue="active">
          <TabsList>
            <TabsTrigger value="active">Active ({active.length})</TabsTrigger>
            <TabsTrigger value="recent">Recent ({jobs.length - active.length})</TabsTrigger>
          </TabsList>
          <TabsContent value="active" className="mt-2">
            {cancelDisabledReason && active.length > 0 && <p className="mb-3 text-xs text-muted-foreground">{cancelDisabledReason}</p>}
            <JobTable jobs={active} cancel={action} />
          </TabsContent>
          <TabsContent value="recent" className="mt-2"><JobTable jobs={jobs.filter(job => !isActiveJob(job))} cancel={action} /></TabsContent>
        </Tabs>
      </CardContent>
    </Card>
  )
}
