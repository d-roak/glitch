"use client";

import { useEffect, useState } from "react";
import { CrownIcon, TrophyIcon, UserCircleIcon } from "@phosphor-icons/react";

import type { WaitlistLeaderboard, WaitlistLeaderboardEntry } from "@/lib/api";
import type { WaitlistUser } from "./WaitlistFlow";

const ENDPOINT = "/api/glitch/v1/waitlist/leaderboard";
const TOP_N = 10;

type State =
  | { status: "loading" }
  | { status: "active"; entries: WaitlistLeaderboardEntry[] }
  | { status: "inactive" }
  | { status: "error"; message: string };

export function Leaderboard({ user }: { user?: WaitlistUser }) {
  const [state, setState] = useState<State>({ status: "loading" });

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const res = await fetch(ENDPOINT, { cache: "no-store" });
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        const data = (await res.json()) as WaitlistLeaderboard;
        if (cancelled) return;
        if (data.status === "active") {
          setState({ status: "active", entries: data.entries });
        } else {
          setState({ status: "inactive" });
        }
      } catch (err) {
        if (cancelled) return;
        setState({
          status: "error",
          message: err instanceof Error ? err.message : "fetch failed",
        });
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <div
      className="rounded-md border overflow-hidden glitch-reveal"
      style={{ background: "var(--color-surface)", borderColor: "var(--color-border)" }}
    >
      <div
        className="flex items-center justify-between px-4 py-2 border-b text-[10px] uppercase tracking-wider"
        style={{ borderColor: "var(--color-border)", color: "var(--color-muted)" }}
      >
        <span className="flex items-center gap-2">
          <TrophyIcon size={12} style={{ color: "var(--color-accent)" }} />
          referrals · leaderboard
        </span>
        <span>top {TOP_N}</span>
      </div>
      <Body state={state} user={user} />
    </div>
  );
}

function Body({ state, user }: { state: State; user?: WaitlistUser }) {
  if (state.status === "loading") return <Empty>loading…</Empty>;
  if (state.status === "error")
    return <Empty>could not load: {state.message}</Empty>;
  if (state.status === "inactive")
    return (
      <Empty>
        leaderboard is not enabled yet — be the first to refer a friend and we&rsquo;ll turn it on.
      </Empty>
    );

  const rows = buildRows(state.entries, user);
  if (rows.length === 0) {
    return <Empty>nobody&rsquo;s referred a friend yet. share your link to land here.</Empty>;
  }

  return (
    <table className="w-full text-sm font-mono">
      <thead>
        <tr className="text-[10px] uppercase tracking-wider" style={{ color: "var(--color-muted)" }}>
          <Th className="w-12 text-left">rank</Th>
          <Th className="text-left">waiter</Th>
          <Th className="text-right w-28">referrals</Th>
        </tr>
      </thead>
      <tbody>
        {rows.map((row, idx) => (
          <Row key={`${row.kind}-${idx}`} row={row} index={idx} />
        ))}
      </tbody>
    </table>
  );
}

type Row =
  | { kind: "entry"; rank: number; priority?: number; email: string; amount_referred: number; isUser: boolean }
  | { kind: "spacer" }
  | { kind: "user"; priority?: number; email: string; amount_referred: number };

/** True when `entry` is the row that represents `user`. */
function matchesUser(entry: WaitlistLeaderboardEntry, user: WaitlistUser): boolean {
  // 1. Strongest signal: same referral link (immutable per user).
  if (user.referral_link && entry.referral_link) {
    if (entry.referral_link.toLowerCase() === user.referral_link.toLowerCase()) {
      return true;
    }
  }
  // 2. Email — exact (upstream returned unmasked) or pattern match against
  //    a masked email like `al***@example.com`.
  if (entry.email && emailMatches(user.email, entry.email)) {
    return true;
  }
  // 3. Last-resort: queue position. Some getwaitlist deployments expose
  //    `priority` consistently, others use it for rank-by-referrals only,
  //    so this is a fallback rather than a primary key.
  if (
    user.priority != null &&
    entry.priority != null &&
    entry.priority === user.priority
  ) {
    return true;
  }
  return false;
}

function emailMatches(userEmail: string, candidate: string): boolean {
  const a = userEmail.trim().toLowerCase();
  const b = candidate.trim().toLowerCase();
  if (a === b) return true;
  if (!b.includes("*")) return false;
  // Convert a masked email (e.g. `al***@example.com`) into a regex.
  const escaped = b.replace(/[.+?^${}()|[\]\\]/g, "\\$&");
  const pattern = "^" + escaped.replace(/\*+/g, ".*") + "$";
  try {
    return new RegExp(pattern).test(a);
  } catch {
    return false;
  }
}

/**
 * Compose the rows to render:
 *  1. Top 10 by referrals (descending), with the user's email substituted in
 *     wherever they appear (matched via referral_link / masked email / priority).
 *  2. If the user signed up and isn't in the top 10, a separator + a pinned
 *     row with their unmasked email, priority, and referrals.
 */
function buildRows(entries: WaitlistLeaderboardEntry[], user?: WaitlistUser): Row[] {
  const sorted = [...entries].sort((a, b) => b.amount_referred - a.amount_referred);
  const top = sorted.slice(0, TOP_N);

  const userInTop = user != null && top.some((e) => matchesUser(e, user));

  const topRows: Row[] = top.map((entry, idx) => {
    const isUser = user != null && matchesUser(entry, user);
    return {
      kind: "entry" as const,
      rank: idx + 1,
      priority: entry.priority ?? undefined,
      email: isUser ? user!.email : entry.email ?? "anonymous",
      amount_referred: entry.amount_referred,
      isUser,
    };
  });

  if (!user || userInTop) return topRows;

  return [
    ...topRows,
    { kind: "spacer" as const },
    {
      kind: "user" as const,
      priority: user.priority,
      email: user.email,
      amount_referred: user.amount_referred,
    },
  ];
}

function Row({ row, index }: { row: Row; index: number }) {
  const delay = { "--row-delay": `${280 + index * 55}ms` } as React.CSSProperties;

  if (row.kind === "spacer") {
    return (
      <tr className="glitch-row" style={delay}>
        <td colSpan={3} className="px-4 py-1 text-center text-[10px]" style={{ color: "var(--color-muted)" }}>
          ···
        </td>
      </tr>
    );
  }

  if (row.kind === "user") {
    return (
      <tr
        className="glitch-row"
        style={{
          ...delay,
          borderTop: "1px solid var(--color-accent)",
          background: "var(--color-accent-soft)",
        }}
      >
        <Td className="text-left tabular-nums" style={{ color: "var(--color-accent)" }}>
          <span className="inline-flex items-center gap-1">
            <UserCircleIcon size={11} weight="fill" />
            #{row.priority?.toLocaleString() ?? "—"}
          </span>
        </Td>
        <Td className="text-left truncate" style={{ color: "var(--color-text)" }}>
          <span className="flex items-center gap-2">
            {row.email}
            <span
              className="text-[9px] uppercase tracking-wider px-1.5 py-0.5 rounded"
              style={{ background: "var(--color-accent)", color: "#001a06" }}
            >
              you
            </span>
          </span>
        </Td>
        <Td className="text-right tabular-nums" style={{ color: "var(--color-text)" }}>
          {row.amount_referred.toLocaleString()}
        </Td>
      </tr>
    );
  }

  const rankColor =
    row.rank === 1
      ? "var(--color-accent)"
      : row.rank === 2
      ? "var(--color-cyan)"
      : row.rank === 3
      ? "var(--color-magenta)"
      : "var(--color-muted)";
  const bg = row.isUser ? "var(--color-accent-soft)" : "transparent";

  return (
    <tr
      className="border-t glitch-row"
      style={{ ...delay, borderColor: "var(--color-border)", background: bg }}
    >
      <Td className="text-left tabular-nums" style={{ color: rankColor }}>
        <span className="inline-flex items-center gap-1">
          {row.rank === 1 && <CrownIcon size={11} weight="fill" />}#{row.rank}
        </span>
      </Td>
      <Td className="text-left truncate" style={{ color: "var(--color-text)" }}>
        <span className="flex items-center gap-2">
          {row.email}
          {row.isUser && (
            <span
              className="text-[9px] uppercase tracking-wider px-1.5 py-0.5 rounded"
              style={{ background: "var(--color-accent)", color: "#001a06" }}
            >
              you
            </span>
          )}
        </span>
      </Td>
      <Td className="text-right tabular-nums" style={{ color: "var(--color-text)" }}>
        {row.amount_referred.toLocaleString()}
      </Td>
    </tr>
  );
}

function Empty({ children }: { children: React.ReactNode }) {
  return (
    <div className="text-xs px-4 py-6 text-center" style={{ color: "var(--color-muted)" }}>
      {children}
    </div>
  );
}

function Th({ children, className = "" }: { children: React.ReactNode; className?: string }) {
  return <th className={`px-4 py-2 font-normal ${className}`}>{children}</th>;
}

function Td({
  children,
  className = "",
  style,
}: {
  children: React.ReactNode;
  className?: string;
  style?: React.CSSProperties;
}) {
  return (
    <td className={`px-4 py-2 ${className}`} style={style}>
      {children}
    </td>
  );
}
