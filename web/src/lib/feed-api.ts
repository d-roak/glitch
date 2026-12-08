import { createDemo } from "./feed-demo.ts"
import { currentMonth, periodKey } from "./feed-format.ts"
import type { CoveragePeriod } from "./feed-format.ts"
import type { Dashboard, Feed, FeedDetail, HealthEntry, Job } from "./feed-types.ts"

function list<T>(json: unknown, key: string): T[] {
  if (json && typeof json === "object" && key in json) {
    const value: unknown = (json as Record<string, unknown>)[key]
    if (Array.isArray(value)) return value as T[]
  }
  throw new Error(`Invalid API response. Expected ${key}.`)
}

function monthKey(month: string) {
  if (!/^\d{4}-(0[1-9]|1[0-2])$/.test(month)) throw new Error("Choose a valid UTC calendar month.")
  return month
}

function feedPath(id: string) {
  if (!/^[\w-]+$/.test(id)) throw new Error("Invalid feed ID.")
  return `/api/feeds/${encodeURIComponent(id)}`
}

async function body(response: Response): Promise<unknown> {
  const text = await response.text()
  if (!response.ok) {
    let message = response.statusText
    if (response.headers.get("content-type")?.includes("application/json")) {
      const payload: unknown = JSON.parse(text)
      if (payload && typeof payload === "object" && "error" in payload && typeof payload.error === "string") {
        message = payload.error
      }
    }
    throw new Error(`HTTP ${response.status}${message ? `: ${message}` : ""}`)
  }
  return JSON.parse(text)
}

export function createFeedClient(fetcher = globalThis.fetch.bind(globalThis), now = Date.now) {
  const demo = createDemo(now)
  let source: "demo" | "server" | undefined

  function request(path: string, init?: RequestInit) {
    return fetcher(path, { ...init, mode: "same-origin", redirect: "error", cache: "no-store" })
  }

  return {
    async dashboard(selection: CoveragePeriod, signal?: AbortSignal): Promise<Dashboard> {
      if (source === "demo") return demo.dashboard(periodKey(selection))
      const period = monthKey(selection.kind === "month" ? selection.value : currentMonth(now()))
      const response = await request(`/api/feeds?period=${period}`, { signal })
      if (response.status === 404 && source !== "server") {
        source = "demo"
        return demo.dashboard(periodKey(selection))
      }
      const feeds = list<Feed>(await body(response), "feeds")
      source = "server"
      const [jobData, healthData] = await Promise.all([
        request("/api/jobs", { signal }).then(body),
        request("/api/health", { signal }).then(body),
      ])
      return {
        feeds, jobs: list<Job>(jobData, "jobs"),
        stalled: list<HealthEntry>(healthData, "feeds").filter((entry) => entry.follow_state === "stalled"),
        period, notice: null, calendarOnly: true, canCancel: false,
      }
    },
    async detail(id: string, period: string, signal?: AbortSignal): Promise<FeedDetail> {
      if (source === "demo") return demo.detail(id)
      const json = await body(await request(`${feedPath(id)}?period=${monthKey(period)}`, { signal }))
      if (!json || typeof json !== "object" || !("feed" in json) || !("status" in json)) throw new Error("Invalid feed detail response.")
      return { ...json, jobs: list<Job>(json, "jobs") } as FeedDetail
    },
    async sync(id: string, period: string) {
      if (source === "demo") return demo.sync(id, period)
      const json = await body(await request(`${feedPath(id)}/sync`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ period: monthKey(period) }),
      }))
      if (!json || typeof json !== "object" || !("job_id" in json) ||
          typeof json.job_id !== "number" || !Number.isSafeInteger(json.job_id)) {
        throw new Error("Invalid Sync receipt. Check Jobs before retrying.")
      }
      return json.job_id
    },
    async cancel(id: number) {
      if (source !== "demo") throw new Error("The feed service does not provide cancellation.")
      demo.cancel(id)
    },
  }
}
