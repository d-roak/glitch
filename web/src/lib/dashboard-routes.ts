const legacy: Record<string, string> = {
  "/index.html": "/",
  "/data": "/data/feeds",
  "/archive": "/data/archive",
  "/feeds": "/data/feeds",
  "/jobs": "/data/jobs",
  "/series-quality": "/data/quality",
  "/studies": "/strategies",
  "/runs": "/strategies?view=backtests",
  "/funnel": "/strategies?view=gates",
  "/ledger": "/strategies/lab/ledger",
  "/compare": "/strategies?view=backtests&report=compare",
  "/maker-competition": "/strategies/lab/maker-competition",
  "/system": "/containers",
  "/system/containers": "/containers",
  "/system/logs": "/containers",
  "/system/terminal": "/containers",
}

export function canonicalDashboardLocation(path: string, search: string) {
  if (path.startsWith("//")) return "/strategies"
  const clean = path.replace(/\/$/, "") || "/"
  const old = clean.startsWith("/studies/") ? clean.slice("/studies".length) : clean
  const destination = (Object.hasOwn(legacy, old) ? legacy[old] : undefined)
    ?? (/^\/run\/[1-9]\d{0,18}$/.test(old) ? old.replace("/run/", "/strategies/lab/") : undefined)
    ?? (/^\/data\/markets(?:\/[a-zA-Z0-9][a-zA-Z0-9_.-]{0,127}){0,2}$/.test(clean) ? clean.slice("/data".length) : undefined)
    ?? (/^\/(feeds|archive)\/[^/]+$/.test(clean) ? `/data${clean}` : clean)
  const [pathname, defaults] = destination.split("?")
  const params = new URLSearchParams(search)
  for (const [key, value] of new URLSearchParams(defaults)) params.set(key, value)
  return pathname + (params.size ? `?${params}` : "")
}

export function containerRoute(path: string) {
  if (path === "/containers") return { name: null, tab: "overview" } as const
  const match = /^\/containers\/([a-zA-Z0-9][a-zA-Z0-9_.-]{0,127})(?:\/(logs|terminal))?$/.exec(path)
  if (match) return { name: match[1], tab: match[2] ?? "overview" }
}

export const dataPages = [
  ["feeds", "Feeds"], ["live-sources", "Live sources"], ["archive", "Archive"], ["jobs", "Jobs"], ["quality", "Quality"],
] as const

export function marketSection(path: string) {
  if (path === "/markets/news") return "News"
  if (path === "/markets/companies") return "Companies"
}

export function jobHref(id: number) {
  return `/data/jobs?job=${id}`
}

export function selectedJobId(params: URLSearchParams) {
  const [value, ...duplicates] = params.getAll("job")
  if (!value || duplicates.length || !/^[1-9]\d*$/.test(value)) return null
  const id = Number(value)
  return Number.isSafeInteger(id) ? id : null
}
