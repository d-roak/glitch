import { ArrowRight } from "lucide-react"
import "./landing.css"

const stages = [
  { title: "Collect", color: "text-chart-2", detail: "Archive public market data with source and receipt times." },
  { title: "Test", color: "text-chart-3", detail: "Evaluate frozen strategies chronologically with fees and slippage." },
  { title: "Review", color: "text-primary", detail: "Keep every trial and inspect paper results alongside their evidence." },
]

export function LandingPage() {
  return <div className="landing-grid flex min-h-svh flex-col">
    <header className="mx-auto flex w-full max-w-6xl items-center justify-between gap-4 px-5 py-5 sm:px-8">
      <span className="landing-wordmark text-sm font-medium">glitch</span>
      <a className="inline-flex items-center gap-2 border border-input bg-card px-3 py-2 text-sm text-primary hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring" href="/strategies">
        Dashboard <ArrowRight className="size-4" aria-hidden="true" />
      </a>
    </header>

    <main className="mx-auto flex w-full max-w-6xl flex-1 flex-col justify-center px-5 pb-10 sm:px-8">
      <section className="relative flex flex-col items-center px-1 pt-18 pb-14 text-center sm:pt-24 sm:pb-20">
        <div className="absolute top-3 left-0 grid gap-1" aria-hidden="true">
          <span className="h-1.5 w-16 bg-chart-4 sm:w-24" />
          <span className="h-1.5 w-10 bg-chart-4/60 sm:w-16" />
        </div>
        <div className="absolute top-3 right-0 grid justify-items-end gap-1" aria-hidden="true">
          <span className="h-1.5 w-10 bg-chart-3 sm:w-16" />
          <span className="h-1.5 w-16 bg-chart-3/60 sm:w-24" />
        </div>
        <h1 className="landing-wordmark text-7xl leading-none font-medium tracking-tighter sm:text-9xl">glitch</h1>
        <div className="mt-4 mb-5 h-[3px] w-20 bg-primary" aria-hidden="true" />
        <p className="text-sm tracking-wider text-destructive">0x00ff</p>
        <p className="mt-4 text-lg tracking-tight sm:text-2xl">Evidence-first market research</p>
        <p className="mt-3 max-w-xl text-sm leading-relaxed text-muted-foreground">
          Collect public data, test strategy hypotheses, and trace paper results back to the data and rules that produced them.
        </p>
      </section>

      <section className="landing-reveal border bg-card" aria-labelledby="research-workflow">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b px-4 py-3 sm:px-5">
          <h2 id="research-workflow" className="flex items-center gap-3 text-xs tracking-wider uppercase">
            <span className="flex gap-1.5" aria-hidden="true">
              <span className="size-2 bg-destructive" />
              <span className="size-2 bg-chart-3" />
              <span className="size-2 bg-primary" />
            </span>
            Research workflow
          </h2>
          <span className="text-xs text-muted-foreground">Paper only</span>
        </div>
        <ol className="grid divide-y sm:grid-cols-3 sm:divide-x sm:divide-y-0">
          {stages.map(({ title, color, detail }) => <li key={title} className="space-y-2 px-4 py-5 sm:px-5">
            <h3 className={`text-sm font-semibold ${color}`}>{title}</h3>
            <p className="text-sm leading-relaxed text-muted-foreground">{detail}</p>
          </li>)}
        </ol>
      </section>
    </main>

    <footer className="mx-auto flex w-full max-w-6xl flex-wrap justify-between gap-2 px-5 py-5 text-xs text-muted-foreground sm:px-8">
      <span>© glitch</span>
      <span>Live eligibility: false</span>
    </footer>
  </div>
}
