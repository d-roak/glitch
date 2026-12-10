import { ArrowRight } from "lucide-react"
import { StrategyPreview } from "./strategy-preview"
import "./landing.css"

// Restored from the server-version branch; the waitlist signup is replaced by a link into the dashboard.
export function LandingPage() {
	return (
		<main className="landing min-h-screen flex flex-col grid-bg font-mono">
			<header className="flex items-center justify-between px-8 py-5">
				<span className="flex items-center gap-2 text-sm tracking-wider">
					<span className="glitch text-base font-medium" data-text="glitch">
						glitch
					</span>
					<span style={{ color: "var(--color-muted)" }}>·</span>
					<span className="text-xs uppercase" style={{ color: "var(--color-muted)" }}>
						v0.1.0
					</span>
				</span>
				<span className="text-[10px] uppercase tracking-wider" style={{ color: "var(--color-muted)" }}>
					early access
				</span>
			</header>

			<section className="flex-1 flex flex-col items-center justify-center px-8 text-center relative pt-12 pb-16">
				<div className="absolute top-0 left-8 bar-accent-stack" aria-hidden>
					<span className="bar-accent" style={{ background: "var(--color-blue)", width: 96 }} />
					<span className="bar-accent" style={{ background: "var(--color-blue)", width: 64, opacity: 0.6 }} />
				</div>
				<div className="absolute top-0 right-8 bar-accent-stack" aria-hidden>
					<span className="bar-accent" style={{ background: "var(--color-magenta)", width: 64 }} />
					<span className="bar-accent" style={{ background: "var(--color-magenta)", width: 96, opacity: 0.6 }} />
				</div>

				<h1
					className="glitch text-7xl md:text-9xl tracking-tighter lowercase font-medium select-none"
					data-text="glitch"
				>
					glitch
				</h1>
				<div className="h-[3px] mt-3 mb-6" style={{ background: "var(--color-accent)", width: "min(420px, 60vw)" }} />
				<p className="text-xs uppercase tracking-[0.3em] mb-10" style={{ color: "var(--color-danger)" }}>
					0x00ff · quant infra for everyone
				</p>

				<p className="max-w-xl text-sm leading-relaxed mb-8" style={{ color: "var(--color-muted)" }}>
					Build trading strategies with code or no-code blocks. One canonical strategy graph, one engine. Across
					CEXs, DEXs, and prediction markets.
				</p>

				<div className="w-full flex justify-center">
					<a
						href="/strategies"
						className="inline-flex items-center gap-2 px-4 py-3 text-xs uppercase tracking-wider font-medium hover:opacity-90 focus-visible:outline-2"
						style={{ background: "var(--color-accent)", color: "#001a06" }}
					>
						Dashboard <ArrowRight size={14} strokeWidth={2.5} aria-hidden="true" />
					</a>
				</div>

				<div className="absolute bottom-0 right-8" aria-hidden>
					<span className="bar-accent block" style={{ background: "var(--color-magenta)", width: 120 }} />
				</div>
			</section>

			<section className="px-8 pb-12 max-w-6xl mx-auto w-full">
				<div className="flex items-center justify-between mb-3">
					<span className="text-[10px] uppercase tracking-[0.3em]" style={{ color: "var(--color-muted)" }}>
						one strategy graph · two surfaces
					</span>
					<span className="text-[10px] uppercase tracking-wider" style={{ color: "var(--color-muted)" }}>
						preview
					</span>
				</div>
				<StrategyPreview />
			</section>

			<footer
				className="px-8 py-5 text-[10px] uppercase tracking-wider flex items-center justify-between"
				style={{ color: "var(--color-muted)" }}
			>
				<span>© glitch</span>
				<span>early access · 0x00ff</span>
			</footer>
		</main>
	)
}
