import Link from "next/link";
import { ChartLineUpIcon, CubeIcon, ShieldCheckIcon, ArrowRightIcon } from "@phosphor-icons/react/dist/ssr";

export default function Landing() {
  return (
    <main className="min-h-screen flex flex-col">
      <header className="flex items-center justify-between px-8 py-6 border-b" style={{ borderColor: "var(--color-border)" }}>
        <Link href="/" className="text-lg font-semibold tracking-tight">
          Glitch
        </Link>
        <nav className="flex items-center gap-6 text-sm" style={{ color: "var(--color-muted)" }}>
          <a href="https://github.com" className="hover:text-white">Docs</a>
          <Link href="/dashboard" className="hover:text-white">Dashboard</Link>
          <Link
            href="/dashboard"
            className="px-3 py-1.5 rounded-md text-white text-sm font-medium"
            style={{ background: "var(--color-accent)" }}
          >
            Sign in
          </Link>
        </nav>
      </header>

      <section className="flex-1 flex flex-col items-center justify-center px-8 text-center max-w-4xl mx-auto">
        <span
          className="text-xs uppercase tracking-[0.2em] px-3 py-1 rounded-full mb-6"
          style={{ background: "var(--color-accent-soft)", color: "var(--color-accent)" }}
        >
          Quant infra for everyone
        </span>
        <h1 className="text-5xl md:text-6xl font-semibold tracking-tight mb-4">
          One strategy graph.<br />Every venue.
        </h1>
        <p className="max-w-2xl text-lg leading-relaxed mb-10" style={{ color: "var(--color-muted)" }}>
          Build strategies with no-code blocks or Python. They run on the same engine, the same risk checks,
          and the same data feeds we use ourselves — across CEXs, DEXs, and prediction markets.
        </p>
        <div className="flex items-center gap-3">
          <Link
            href="/dashboard"
            className="inline-flex items-center gap-2 px-5 py-3 rounded-md text-white font-medium"
            style={{ background: "var(--color-accent)" }}
          >
            Open dashboard <ArrowRightIcon size={16} weight="bold" />
          </Link>
          <a
            href="https://github.com"
            className="inline-flex items-center gap-2 px-5 py-3 rounded-md font-medium border"
            style={{ borderColor: "var(--color-border)", color: "var(--color-text)" }}
          >
            Read the docs
          </a>
        </div>
      </section>

      <section className="grid md:grid-cols-3 gap-6 px-8 pb-20 max-w-6xl mx-auto w-full">
        <Feature
          icon={<CubeIcon size={22} />}
          title="One graph, two surfaces"
          body="No-code blocks and Python both compile to the same canonical strategy graph. Switch authoring modes without losing fidelity."
        />
        <Feature
          icon={<ChartLineUpIcon size={22} />}
          title="Aggregated venues"
          body="Say buy BTC 10× — the aggregator picks the venue and normalizes size, fees, and timing across CEXs, DEXs, and prediction markets."
        />
        <Feature
          icon={<ShieldCheckIcon size={22} />}
          title="Risk-first execution"
          body="Every strategy carries machine-checked risk constraints. The engine refuses orders that violate them."
        />
      </section>

      <footer
        className="px-8 py-6 text-xs flex items-center justify-between border-t"
        style={{ borderColor: "var(--color-border)", color: "var(--color-muted)" }}
      >
        <span>© Glitch</span>
        <span>v0.1.0 — early access</span>
      </footer>
    </main>
  );
}

function Feature({ icon, title, body }: { icon: React.ReactNode; title: string; body: string }) {
  return (
    <div
      className="rounded-xl p-6 border"
      style={{ background: "var(--color-surface)", borderColor: "var(--color-border)" }}
    >
      <div
        className="w-9 h-9 rounded-md flex items-center justify-center mb-4"
        style={{ background: "var(--color-accent-soft)", color: "var(--color-accent)" }}
      >
        {icon}
      </div>
      <h3 className="font-medium mb-2">{title}</h3>
      <p className="text-sm leading-relaxed" style={{ color: "var(--color-muted)" }}>
        {body}
      </p>
    </div>
  );
}
