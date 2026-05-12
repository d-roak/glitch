import Link from "next/link";
import { ArrowLeftIcon, CubeIcon, CodeIcon } from "@phosphor-icons/react/dist/ssr";

export default function NewStrategy() {
  return (
    <main className="min-h-screen px-8 py-8 max-w-4xl mx-auto">
      <Link
        href="/dashboard"
        className="inline-flex items-center gap-1 text-xs mb-6"
        style={{ color: "var(--color-muted)" }}
      >
        <ArrowLeftIcon size={12} /> Dashboard
      </Link>

      <h1 className="text-2xl font-semibold tracking-tight mb-1">New strategy</h1>
      <p className="text-sm mb-8" style={{ color: "var(--color-muted)" }}>
        Both modes compile to the same strategy graph. You can switch from blocks to Python later.
      </p>

      <div className="grid md:grid-cols-2 gap-4">
        <Link
          href="/strategies/draft/edit"
          className="rounded-xl border p-6 hover:border-white/20 transition-colors block"
          style={{ background: "var(--color-surface)", borderColor: "var(--color-border)" }}
        >
          <div
            className="w-10 h-10 rounded-md flex items-center justify-center mb-4"
            style={{ background: "var(--color-accent-soft)", color: "var(--color-accent)" }}
          >
            <CubeIcon size={20} />
          </div>
          <h2 className="font-medium mb-1">Blocks</h2>
          <p className="text-sm" style={{ color: "var(--color-muted)" }}>
            Drag typed nodes onto a canvas. Wire sources into indicators, gate actions with conditions.
          </p>
        </Link>

        <div
          className="rounded-xl border p-6 opacity-50"
          style={{ background: "var(--color-surface)", borderColor: "var(--color-border)" }}
        >
          <div
            className="w-10 h-10 rounded-md flex items-center justify-center mb-4"
            style={{ background: "var(--color-surface-2)", color: "var(--color-muted)" }}
          >
            <CodeIcon size={20} />
          </div>
          <h2 className="font-medium mb-1">
            Python <span className="text-xs ml-2" style={{ color: "var(--color-muted)" }}>coming soon</span>
          </h2>
          <p className="text-sm" style={{ color: "var(--color-muted)" }}>
            Author with the <code>glitch_sdk</code> declarative SDK or sandboxed procedural scripts.
          </p>
        </div>
      </div>
    </main>
  );
}
