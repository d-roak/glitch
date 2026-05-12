"use client";

import Link from "next/link";
import { useState } from "react";
import { ArrowLeftIcon, FloppyDiskIcon, RocketIcon, SlidersIcon } from "@phosphor-icons/react";

import type { BuilderState, RiskEnvelope, Schedule } from "@/lib/strategy-graph";

type Props = {
  state: BuilderState;
  onChange: (patch: Partial<BuilderState>) => void;
  onSave: () => void;
  saveState: SaveState;
};

export type SaveState =
  | { status: "idle" }
  | { status: "saving" }
  | { status: "saved" }
  | { status: "error"; message: string };

export function TopBar({ state, onChange, onSave, saveState }: Props) {
  const [showRisk, setShowRisk] = useState(false);

  return (
    <header
      className="flex items-center justify-between px-6 py-3 border-b shrink-0 relative"
      style={{ background: "var(--color-surface)", borderColor: "var(--color-border)" }}
    >
      <div className="flex items-center gap-4">
        <Link
          href="/dashboard"
          className="inline-flex items-center gap-1 text-xs"
          style={{ color: "var(--color-muted)" }}
        >
          <ArrowLeftIcon size={12} />
          Dashboard
        </Link>
        <input
          className="px-2 py-1 rounded-md text-sm w-64 font-medium"
          style={{ background: "var(--color-surface-2)", color: "var(--color-text)" }}
          value={state.name}
          onChange={(e) => onChange({ name: e.target.value })}
        />
        <ScheduleSelect value={state.schedule} onChange={(schedule) => onChange({ schedule })} />
      </div>

      <div className="flex items-center gap-2">
        <SaveBadge state={saveState} />
        <button
          type="button"
          onClick={() => setShowRisk((v) => !v)}
          className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md text-sm border"
          style={{
            borderColor: "var(--color-border)",
            color: "var(--color-text)",
            background: showRisk ? "var(--color-surface-2)" : "transparent",
          }}
        >
          <SlidersIcon size={14} /> Risk
        </button>
        <button
          type="button"
          onClick={onSave}
          disabled={saveState.status === "saving"}
          className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md text-sm font-medium disabled:opacity-50"
          style={{ background: "var(--color-surface-2)", color: "var(--color-text)" }}
        >
          <FloppyDiskIcon size={14} /> Save draft
        </button>
        <button
          type="button"
          className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-md text-sm font-medium text-white"
          style={{ background: "var(--color-accent)" }}
          disabled
          title="Publish ships in the next slice"
        >
          <RocketIcon size={14} /> Publish
        </button>
      </div>

      {showRisk && (
        <RiskPopover
          risk={state.risk}
          onChange={(risk) => onChange({ risk })}
          onClose={() => setShowRisk(false)}
        />
      )}
    </header>
  );
}

function ScheduleSelect({ value, onChange }: { value: Schedule; onChange: (s: Schedule) => void }) {
  return (
    <div className="flex items-center gap-2 text-xs" style={{ color: "var(--color-muted)" }}>
      <span>Schedule</span>
      <select
        className="px-2 py-1 rounded-md text-xs"
        style={{ background: "var(--color-surface-2)", color: "var(--color-text)" }}
        value={value.type}
        onChange={(e) => {
          const t = e.target.value as Schedule["type"];
          if (t === "on_event") onChange({ type: "on_event" });
          else if (t === "on_timer") onChange({ type: "on_timer" });
          else onChange({ type: "on_interval", every: "1m" });
        }}
      >
        <option value="on_event">on event</option>
        <option value="on_interval">on interval</option>
        <option value="on_timer">on timer</option>
      </select>
      {value.type === "on_interval" && (
        <input
          className="px-2 py-1 rounded-md text-xs w-16"
          style={{ background: "var(--color-surface-2)", color: "var(--color-text)" }}
          value={value.every}
          onChange={(e) => onChange({ type: "on_interval", every: e.target.value })}
        />
      )}
    </div>
  );
}

function SaveBadge({ state }: { state: SaveState }) {
  if (state.status === "idle") return null;
  const labels: Record<Exclude<SaveState["status"], "idle">, string> = {
    saving: "saving…",
    saved: "saved",
    error: "save failed",
  };
  const colors: Record<Exclude<SaveState["status"], "idle">, string> = {
    saving: "var(--color-muted)",
    saved: "var(--color-success)",
    error: "var(--color-danger)",
  };
  const status = state.status as Exclude<SaveState["status"], "idle">;
  return (
    <span className="text-xs" style={{ color: colors[status] }}>
      {state.status === "error" ? state.message : labels[status]}
    </span>
  );
}

function RiskPopover({
  risk,
  onChange,
  onClose,
}: {
  risk: RiskEnvelope;
  onChange: (r: RiskEnvelope) => void;
  onClose: () => void;
}) {
  return (
    <div
      className="absolute right-6 top-14 w-72 rounded-xl border p-4 z-10 shadow-xl"
      style={{ background: "var(--color-surface)", borderColor: "var(--color-border)" }}
    >
      <div className="flex items-center justify-between mb-3">
        <span className="text-xs uppercase tracking-wider" style={{ color: "var(--color-muted)" }}>
          Risk envelope
        </span>
        <button type="button" onClick={onClose} className="text-xs" style={{ color: "var(--color-muted)" }}>
          close
        </button>
      </div>
      <div className="space-y-2">
        <RiskRow
          label="Max notional % portfolio"
          value={risk.max_notional_pct_portfolio ?? ""}
          onChange={(v) => onChange({ ...risk, max_notional_pct_portfolio: v || undefined })}
        />
        <RiskRow
          label="Max leverage"
          value={risk.max_leverage?.toString() ?? ""}
          onChange={(v) => onChange({ ...risk, max_leverage: v ? Number(v) : undefined })}
        />
        <RiskRow
          label="Max concurrent positions"
          value={risk.max_concurrent_positions?.toString() ?? ""}
          onChange={(v) => onChange({ ...risk, max_concurrent_positions: v ? Number(v) : undefined })}
        />
        <RiskRow
          label="Stop loss %"
          value={risk.stop_loss_pct ?? ""}
          onChange={(v) => onChange({ ...risk, stop_loss_pct: v || undefined })}
        />
        <RiskRow
          label="Take profit %"
          value={risk.take_profit_pct ?? ""}
          onChange={(v) => onChange({ ...risk, take_profit_pct: v || undefined })}
        />
        <RiskRow
          label="Cooldown (seconds)"
          value={risk.cooldown_seconds?.toString() ?? ""}
          onChange={(v) => onChange({ ...risk, cooldown_seconds: v ? Number(v) : undefined })}
        />
      </div>
    </div>
  );
}

function RiskRow({
  label,
  value,
  onChange,
}: {
  label: string;
  value: string;
  onChange: (v: string) => void;
}) {
  return (
    <div className="flex items-center justify-between gap-2 text-xs">
      <span style={{ color: "var(--color-muted)" }}>{label}</span>
      <input
        className="px-2 py-1 rounded-md w-24 text-right tabular-nums"
        style={{ background: "var(--color-surface-2)", color: "var(--color-text)" }}
        value={value}
        onChange={(e) => onChange(e.target.value)}
      />
    </div>
  );
}
