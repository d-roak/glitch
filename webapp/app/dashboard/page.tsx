import Link from "next/link";
import {
  ArrowLeftIcon,
  CircleIcon,
  CircleNotchIcon,
  CurrencyCircleDollarIcon,
  PlusIcon,
  PulseIcon,
  ShieldCheckIcon,
} from "@phosphor-icons/react/dist/ssr";

import { api } from "@/lib/api";
import type { Portfolio, Strategy, Venue } from "@/lib/api";
import { PortfolioStream } from "@/components/PortfolioStream";

export const dynamic = "force-dynamic";

export default async function Dashboard() {
  const [strategies, portfolio, venues] = await Promise.all([
    safe(() => api.strategies.list(), [] as Strategy[]),
    safe(() => api.portfolio(), null as Portfolio | null),
    safe(() => api.venues(), [] as Venue[]),
  ]);

  return (
    <main className="min-h-screen px-8 py-8 max-w-6xl mx-auto">
      <header className="flex items-center justify-between mb-8">
        <div>
          <Link
            href="/"
            className="inline-flex items-center gap-1 text-xs mb-2"
            style={{ color: "var(--color-muted)" }}
          >
            <ArrowLeftIcon size={12} /> Back
          </Link>
          <h1 className="text-2xl font-semibold tracking-tight">Dashboard</h1>
        </div>
        <div className="flex items-center gap-3">
          <ConnectionPill connected={portfolio !== null} />
          <Link
            href="/strategies/new"
            className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md text-sm font-medium text-white"
            style={{ background: "var(--color-accent)" }}
          >
            <PlusIcon size={14} weight="bold" /> New strategy
          </Link>
        </div>
      </header>

      <section className="grid md:grid-cols-3 gap-4 mb-8">
        <Stat
          icon={<CurrencyCircleDollarIcon size={18} />}
          label="Equity"
          value={portfolio ? formatUsd(portfolio.equity_usd) : "—"}
        />
        <Stat
          icon={<PulseIcon size={18} />}
          label="Unrealized P&L"
          value={portfolio ? formatUsd(portfolio.unrealized_pnl_usd) : "—"}
          accent={portfolio ? signColor(portfolio.unrealized_pnl_usd) : undefined}
        />
        <Stat
          icon={<ShieldCheckIcon size={18} />}
          label="Venues connected"
          value={`${venues.filter((v) => v.connected).length} / ${venues.length}`}
        />
      </section>

      <PortfolioStream initial={portfolio} />

      <section className="grid lg:grid-cols-2 gap-6 mt-8">
        <Card title="Strategies">
          {strategies.length === 0 ? (
            <EmptyState text="No strategies yet. Create one to get started." />
          ) : (
            <ul className="divide-y" style={{ borderColor: "var(--color-border)" }}>
              {strategies.map((s) => (
                <li key={s.id} className="py-3 flex items-start justify-between">
                  <div>
                    <div className="font-medium">{s.name}</div>
                    <div className="text-sm" style={{ color: "var(--color-muted)" }}>
                      {s.description}
                    </div>
                  </div>
                  <StatusBadge status={s.status} />
                </li>
              ))}
            </ul>
          )}
        </Card>

        <Card title="Venues">
          <ul className="divide-y" style={{ borderColor: "var(--color-border)" }}>
            {venues.map((v) => (
              <li key={v.id} className="py-3 flex items-center justify-between">
                <span className="font-medium capitalize">{v.kind}</span>
                <span
                  className="text-xs"
                  style={{ color: v.connected ? "var(--color-success)" : "var(--color-muted)" }}
                >
                  {v.connected ? "connected" : "not connected"}
                </span>
              </li>
            ))}
          </ul>
        </Card>
      </section>

      <section className="mt-8">
        <Card title="Positions">
          {!portfolio || portfolio.positions.length === 0 ? (
            <EmptyState text="No open positions." />
          ) : (
            <table className="w-full text-sm">
              <thead style={{ color: "var(--color-muted)" }}>
                <tr className="text-left">
                  <Th>Asset</Th>
                  <Th>Venue</Th>
                  <Th className="text-right">Size</Th>
                  <Th className="text-right">Notional</Th>
                  <Th className="text-right">Avg entry</Th>
                  <Th className="text-right">Mark</Th>
                </tr>
              </thead>
              <tbody>
                {portfolio.positions.map((p, i) => (
                  <tr key={`${p.asset}-${i}`} className="border-t" style={{ borderColor: "var(--color-border)" }}>
                    <Td>{p.asset}</Td>
                    <Td className="capitalize">{p.venue}</Td>
                    <Td className="text-right tabular-nums">{p.size}</Td>
                    <Td className="text-right tabular-nums">{formatUsd(p.notional_usd)}</Td>
                    <Td className="text-right tabular-nums">{formatUsd(p.avg_entry_usd)}</Td>
                    <Td className="text-right tabular-nums">{formatUsd(p.mark_usd)}</Td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </Card>
      </section>
    </main>
  );
}

async function safe<T>(fn: () => Promise<T>, fallback: T): Promise<T> {
  try {
    return await fn();
  } catch (err) {
    console.error("api error", err);
    return fallback;
  }
}

function formatUsd(value: string | number): string {
  const n = typeof value === "string" ? Number(value) : value;
  return n.toLocaleString("en-US", { style: "currency", currency: "USD", maximumFractionDigits: 2 });
}

function signColor(value: string | number): string {
  const n = typeof value === "string" ? Number(value) : value;
  return n >= 0 ? "var(--color-success)" : "var(--color-danger)";
}

function Card({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section
      className="rounded-xl border p-5"
      style={{ background: "var(--color-surface)", borderColor: "var(--color-border)" }}
    >
      <h2 className="font-medium mb-3">{title}</h2>
      {children}
    </section>
  );
}

function Stat({
  icon,
  label,
  value,
  accent,
}: {
  icon: React.ReactNode;
  label: string;
  value: string;
  accent?: string;
}) {
  return (
    <div
      className="rounded-xl border p-5"
      style={{ background: "var(--color-surface)", borderColor: "var(--color-border)" }}
    >
      <div className="flex items-center gap-2 text-xs mb-2" style={{ color: "var(--color-muted)" }}>
        {icon}
        <span>{label}</span>
      </div>
      <div className="text-2xl font-semibold tabular-nums" style={{ color: accent ?? "var(--color-text)" }}>
        {value}
      </div>
    </div>
  );
}

function StatusBadge({ status }: { status: Strategy["status"] }) {
  const palette: Record<Strategy["status"], { bg: string; fg: string; label: string }> = {
    draft: { bg: "#14141a", fg: "#9aa3b8", label: "draft" },
    backtesting: { bg: "#0a2a30", fg: "var(--color-cyan)", label: "backtest" },
    live: { bg: "var(--color-accent-soft)", fg: "var(--color-accent)", label: "live" },
    stopped: { bg: "#2a0e12", fg: "var(--color-danger)", label: "stopped" },
  };
  const p = palette[status];
  return (
    <span
      className="text-xs px-2 py-1 rounded-md font-medium"
      style={{ background: p.bg, color: p.fg }}
    >
      {p.label}
    </span>
  );
}

function ConnectionPill({ connected }: { connected: boolean }) {
  return (
    <span
      className="inline-flex items-center gap-2 text-xs px-3 py-1.5 rounded-full border"
      style={{ borderColor: "var(--color-border)", color: "var(--color-muted)" }}
    >
      {connected ? (
        <CircleIcon size={10} weight="fill" color="var(--color-success)" />
      ) : (
        <CircleNotchIcon size={10} className="animate-spin" />
      )}
      {connected ? "API connected" : "API unreachable"}
    </span>
  );
}

function EmptyState({ text }: { text: string }) {
  return (
    <div className="text-sm py-6 text-center" style={{ color: "var(--color-muted)" }}>
      {text}
    </div>
  );
}

function Th({ children, className = "" }: { children: React.ReactNode; className?: string }) {
  return <th className={`pb-2 pr-3 font-normal ${className}`}>{children}</th>;
}

function Td({ children, className = "" }: { children: React.ReactNode; className?: string }) {
  return <td className={`py-2 pr-3 ${className}`}>{children}</td>;
}
