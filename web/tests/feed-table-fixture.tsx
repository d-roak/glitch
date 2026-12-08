import { renderToStaticMarkup } from "react-dom/server"
import { TooltipProvider } from "../src/components/ui/tooltip"
import { FeedTable } from "../src/feeds-page"
import { createFeedsClient } from "../src/lib/feeds-api"

export async function renderFeedTableFixture() {
  const api = createFeedsClient(async () => new Response(null, { status: 404 }))
  const { feeds } = await api.list("2026-12")
  feeds[0].feed.venue = "<img src=x onerror=alert(1)>"
  return renderToStaticMarkup(
    <TooltipProvider><FeedTable feeds={feeds} jobs={[]} pending={null} open={() => {}} sync={() => {}} /></TooltipProvider>,
  )
}
