"use client";

import { Handle, Position, type NodeProps } from "@xyflow/react";

import { inputSlots, producesNumeric, isTriggerable, type AnyNodeData } from "@/lib/strategy-graph";

const KIND_COLORS: Record<AnyNodeData["kind"], { bg: string; fg: string }> = {
  source: { bg: "#1c2030", fg: "#9aa3b8" },
  indicator: { bg: "#2a2350", fg: "#a89cff" },
  condition: { bg: "#3a2f1f", fg: "#fbbf24" },
  action: { bg: "#173726", fg: "#4ade80" },
  timer: { bg: "#1f2f3a", fg: "#7dd3fc" },
  var: { bg: "#2a1f3a", fg: "#d8b4fe" },
};

const HEADER_HEIGHT = 24;
const SLOT_STRIDE = 18;
const BODY_TOP_PADDING = 8;

export function BlockNode({ data, selected }: NodeProps) {
  const d = (data as { payload: AnyNodeData }).payload;
  const palette = KIND_COLORS[d.kind];
  const slots = inputSlots(d);
  const summary = describe(d);
  const hasOutput = producesNumeric(d) || isTriggerable(d);

  return (
    <div
      className="rounded-lg border text-xs relative"
      style={{
        background: "var(--color-surface)",
        borderColor: selected ? "var(--color-accent)" : "var(--color-border)",
        minWidth: 180,
      }}
    >
      <div
        className="px-3 py-1.5 rounded-t-lg flex items-center justify-between text-[10px] uppercase tracking-wider font-medium"
        style={{ background: palette.bg, color: palette.fg, height: HEADER_HEIGHT }}
      >
        <span>{d.kind}</span>
        <span style={{ color: palette.fg, opacity: 0.7 }}>{kindBadge(d)}</span>
      </div>

      <div className="px-3 py-2" style={{ color: "var(--color-text)" }}>
        {summary}
        {slots.map((slot, idx) => (
          <div
            key={`${slot}-label`}
            className="absolute text-[9px] pointer-events-none"
            style={{
              left: 10,
              top: HEADER_HEIGHT + BODY_TOP_PADDING + idx * SLOT_STRIDE,
              color: "var(--color-muted)",
            }}
          >
            {slot}
          </div>
        ))}
      </div>

      {slots.map((slot, idx) => (
        <Handle
          key={slot}
          id={slot}
          type="target"
          position={Position.Left}
          style={{
            top: HEADER_HEIGHT + BODY_TOP_PADDING + idx * SLOT_STRIDE + 4,
            background: "var(--color-accent)",
          }}
        />
      ))}

      {hasOutput && (
        <Handle
          id="out"
          type="source"
          position={Position.Right}
          style={{ background: "var(--color-accent)" }}
        />
      )}
    </div>
  );
}

function kindBadge(d: AnyNodeData): string {
  switch (d.kind) {
    case "source":
      return d.field;
    case "indicator":
      return d.fn;
    case "condition":
      return d.op;
    case "action":
      return d.action;
    case "timer":
      return d.fn;
    case "var":
      return "var";
  }
}

function describe(d: AnyNodeData): string {
  switch (d.kind) {
    case "source":
      return d.market ? `${d.market.slug}/${d.market.outcome}` : (d.asset ?? "—");
    case "indicator":
      return d.window ? `${d.fn} ${d.window}` : d.fn;
    case "condition":
      if (d.op === "lt" || d.op === "gt") return `${d.op} ${d.value ?? "?"}`;
      if (d.op === "between") return `${d.low ?? "?"} … ${d.high ?? "?"}`;
      if (d.op === "crosses_above" || d.op === "crosses_below") return `${d.op} ${d.value ?? "?"}`;
      return d.op;
    case "action":
      if (d.action === "open_position" || d.action === "place_order")
        return `${d.action} ${d.side ?? ""} ${d.asset ?? ""}`.trim();
      if (d.action === "close_position") return `close ${d.asset ?? ""}`.trim();
      if (d.action === "set_stop") return `stop ${d.pct ?? "?"}`;
      if (d.action === "set_take_profit") return `take ${d.pct ?? "?"}`;
      return d.action;
    case "timer":
      if (d.fn === "every") return `every ${d.interval ?? "?"}`;
      if (d.fn === "at") return `at ${d.time ?? "?"}`;
      if (d.fn === "after") return `after ${d.delay ?? "?"}`;
      return d.fn;
    case "var":
      return `= ${d.initial}`;
  }
}
