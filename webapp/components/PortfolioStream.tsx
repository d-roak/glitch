"use client";

import { useEffect, useState } from "react";
import { BroadcastIcon } from "@phosphor-icons/react";

import type { Portfolio } from "@/lib/api";

export function PortfolioStream({ initial }: { initial: Portfolio | null }) {
  const [portfolio, setPortfolio] = useState<Portfolio | null>(initial);
  const [connected, setConnected] = useState(false);

  useEffect(() => {
    const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
    const url = `${proto}//${window.location.host}/api/glitch/v1/streams/portfolio`;
    const ws = new WebSocket(url);
    ws.onopen = () => setConnected(true);
    ws.onclose = () => setConnected(false);
    ws.onmessage = (event) => {
      try {
        setPortfolio(JSON.parse(event.data));
      } catch {
        // ignore malformed frames
      }
    };
    return () => ws.close();
  }, []);

  if (!portfolio) return null;

  const asOf = new Date(portfolio.as_of).toLocaleTimeString();

  return (
    <div
      className="rounded-xl border px-5 py-3 flex items-center justify-between text-sm"
      style={{ background: "var(--color-surface-2)", borderColor: "var(--color-border)" }}
    >
      <span style={{ color: "var(--color-muted)" }}>
        Live as of <span style={{ color: "var(--color-text)" }}>{asOf}</span>
      </span>
      <span
        className="inline-flex items-center gap-2 text-xs"
        style={{ color: connected ? "var(--color-success)" : "var(--color-muted)" }}
      >
        <BroadcastIcon size={12} weight={connected ? "fill" : "regular"} />
        {connected ? "Streaming" : "Disconnected"}
      </span>
    </div>
  );
}
