import { renderToStaticMarkup } from "react-dom/server"
import { LogText } from "../src/system-page"

export function renderLogFixture() {
  return renderToStaticMarkup(<LogText lines={["one", "<img src=x onerror=alert(1)>"]} wrap />)
}
