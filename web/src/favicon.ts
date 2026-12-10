// Animates the favicon "g" with short glitch bursts. Only Firefox animates SVG favicons, so other browsers get
// canvas frames swapped into the icon link. public/favicon.svg stays as the resting frame and no-JS fallback.
const SIZE = 64
const FONT = '700 50px ui-monospace, "SF Mono", Menlo, Consolas, monospace'
// Same palette as the wordmark: --destructive, --ring and white.
const RED = "#ef4444"
const CYAN = "#22d3ee"
const WHITE = "#ffffff"
const BURST_FRAMES = 5
const FRAME_MS = 70

const jitter = (range: number) => Math.round((Math.random() * 2 - 1) * range)

export function animateFavicon() {
  if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return
  const link = document.querySelector<HTMLLinkElement>('link[rel="icon"]')
  if (!link) throw new Error('index.html must declare <link rel="icon"> for the animated favicon')
  const glyph = document.createElement("canvas")
  const frame = document.createElement("canvas")
  glyph.width = glyph.height = frame.width = frame.height = SIZE
  const g = glyph.getContext("2d"), f = frame.getContext("2d")
  // ponytail: no 2D canvas means no animation; the static SVG favicon still shows.
  if (!g || !f) return

  function draw(spread: number) {
    if (!g || !f) return
    g.clearRect(0, 0, SIZE, SIZE)
    g.font = FONT
    g.textAlign = "center"
    for (const [color, dx, dy] of [
      [RED, -2 - spread + jitter(spread), jitter(spread / 2)],
      [CYAN, 2 + spread + jitter(spread), jitter(spread / 2)],
      [WHITE, jitter(spread / 3), 0],
    ] as const) {
      g.fillStyle = color
      g.fillText("g", 32 + dx, 40 + dy)
    }
    f.clearRect(0, 0, SIZE, SIZE)
    f.fillStyle = "#000"
    f.beginPath()
    f.roundRect(0, 0, SIZE, SIZE, 12)
    f.fill()
    // Shear a few horizontal slices sideways during a burst.
    for (let y = 0; y < SIZE; y += 8) {
      const shift = spread && Math.random() < 0.35 ? jitter(spread * 2) : 0
      f.drawImage(glyph, 0, y, SIZE, 8, shift, y, SIZE, 8)
    }
    link!.type = "image/png"
    link!.href = frame.toDataURL("image/png")
  }

  function burst(step: number) {
    if (step === BURST_FRAMES) {
      draw(0)
      setTimeout(() => burst(0), 2200 + Math.random() * 2400)
      return
    }
    draw(2 + Math.random() * 3)
    setTimeout(() => burst(step + 1), FRAME_MS)
  }

  draw(0)
  setTimeout(() => burst(0), 1200)
}
