import { lazy, Suspense } from "react"
import { LandingPage } from "./landing-page"
import { canonicalDashboardLocation } from "./lib/dashboard-routes"

const Dashboard = lazy(() => import("./App"))

export function AppEntry() {
  const { pathname, search } = window.location
  if (canonicalDashboardLocation(pathname, search).split("?")[0] === "/") {
    return <LandingPage />
  }
  return <Suspense fallback={<p role="status" className="p-4">Opening dashboard…</p>}>
    <Dashboard />
  </Suspense>
}
