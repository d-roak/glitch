"use client";

import { TrashIcon } from "@phosphor-icons/react";

import type { AnyNodeData, BuilderNode, SizeLiteral } from "@/lib/strategy-graph";

type Props = {
  node: BuilderNode | null;
  onChange: (id: string, data: AnyNodeData) => void;
  onDelete: (id: string) => void;
};

export function Inspector({ node, onChange, onDelete }: Props) {
  if (!node) {
    return (
      <div className="p-4 text-sm" style={{ color: "var(--color-muted)" }}>
        Select a node to edit its parameters.
      </div>
    );
  }

  const set = (patch: Partial<AnyNodeData>) =>
    onChange(node.id, { ...node.data, ...patch } as AnyNodeData);

  return (
    <div className="p-4 space-y-3 text-sm">
      <div className="flex items-center justify-between">
        <span className="text-xs uppercase tracking-wider" style={{ color: "var(--color-muted)" }}>
          {node.data.kind} · {node.id}
        </span>
        <button
          type="button"
          onClick={() => onDelete(node.id)}
          className="p-1 rounded hover:bg-white/5"
          style={{ color: "var(--color-danger)" }}
          aria-label="Delete node"
        >
          <TrashIcon size={14} />
        </button>
      </div>

      <Fields node={node} set={set} />
    </div>
  );
}

function Fields({ node, set }: { node: BuilderNode; set: (p: Partial<AnyNodeData>) => void }) {
  const d = node.data;
  switch (d.kind) {
    case "source":
      return (
        <>
          <Select
            label="Venue"
            value={d.venue}
            options={["auto", "binance", "polymarket", "uniswap"]}
            onChange={(v) => set({ venue: v as typeof d.venue })}
          />
          {d.market ? (
            <>
              <Text
                label="Market slug"
                value={d.market.slug}
                onChange={(v) => set({ market: { ...d.market!, slug: v } })}
              />
              <Select
                label="Outcome"
                value={d.market.outcome}
                options={["yes", "no"]}
                onChange={(v) => set({ market: { ...d.market!, outcome: v } })}
              />
            </>
          ) : (
            <Text label="Asset" value={d.asset ?? ""} onChange={(v) => set({ asset: v })} />
          )}
          <Select
            label="Field"
            value={d.field}
            options={["price", "bid", "ask", "mid", "volume", "funding_rate"]}
            onChange={(v) => set({ field: v as typeof d.field })}
          />
        </>
      );

    case "indicator":
      return (
        <>
          <Select
            label="Function"
            value={d.fn}
            options={[
              "sma",
              "ema",
              "rolling_max",
              "rolling_min",
              "pct_change",
              "pct_change_from",
              "zscore",
            ]}
            onChange={(v) => set({ fn: v as typeof d.fn })}
          />
          {d.fn !== "pct_change_from" && (
            <Text label="Window" value={d.window ?? ""} onChange={(v) => set({ window: v })} placeholder="5m" />
          )}
        </>
      );

    case "condition":
      return (
        <>
          <Select
            label="Operator"
            value={d.op}
            options={[
              "lt",
              "gt",
              "between",
              "crosses_above",
              "crosses_below",
              "crossover",
              "and",
              "or",
              "not",
            ]}
            onChange={(v) => set({ op: v as typeof d.op })}
          />
          {(d.op === "lt" ||
            d.op === "gt" ||
            d.op === "crosses_above" ||
            d.op === "crosses_below") && (
            <Text label="Value" value={d.value ?? ""} onChange={(v) => set({ value: v })} />
          )}
          {d.op === "between" && (
            <>
              <Text label="Low" value={d.low ?? ""} onChange={(v) => set({ low: v })} />
              <Text label="High" value={d.high ?? ""} onChange={(v) => set({ high: v })} />
            </>
          )}
        </>
      );

    case "action":
      return (
        <>
          <Select
            label="Action"
            value={d.action}
            options={[
              "open_position",
              "close_position",
              "place_order",
              "cancel_all",
              "set_stop",
              "set_take_profit",
            ]}
            onChange={(v) => set({ action: v as typeof d.action })}
          />
          {(d.action === "open_position" || d.action === "place_order") && (
            <>
              <Select
                label="Side"
                value={d.side ?? "buy"}
                options={["buy", "sell"]}
                onChange={(v) => set({ side: v as typeof d.side })}
              />
              <Text label="Asset" value={d.asset ?? ""} onChange={(v) => set({ asset: v })} />
              <SizeField value={d.size} onChange={(size) => set({ size })} />
              {d.action === "open_position" && (
                <NumberField
                  label="Leverage"
                  value={d.leverage}
                  onChange={(n) => set({ leverage: n })}
                />
              )}
              {d.action === "place_order" && (
                <Text label="Limit price" value={d.limit ?? ""} onChange={(v) => set({ limit: v })} />
              )}
            </>
          )}
          {d.action === "close_position" && (
            <Text label="Asset" value={d.asset ?? ""} onChange={(v) => set({ asset: v })} />
          )}
          {(d.action === "set_stop" || d.action === "set_take_profit") && (
            <Text label="Percent" value={d.pct ?? ""} onChange={(v) => set({ pct: v })} />
          )}
        </>
      );

    case "timer":
      return (
        <>
          <Select
            label="Function"
            value={d.fn}
            options={["every", "at", "after"]}
            onChange={(v) => set({ fn: v as typeof d.fn })}
          />
          {d.fn === "every" && (
            <Text label="Interval" value={d.interval ?? ""} onChange={(v) => set({ interval: v })} />
          )}
          {d.fn === "at" && (
            <Text label="Time" value={d.time ?? ""} onChange={(v) => set({ time: v })} placeholder="HH:MM" />
          )}
          {d.fn === "after" && (
            <Text label="Delay" value={d.delay ?? ""} onChange={(v) => set({ delay: v })} />
          )}
        </>
      );

    case "var":
      return (
        <>
          <Text label="Initial" value={d.initial} onChange={(v) => set({ initial: v })} />
          <Text label="Note" value={d.note ?? ""} onChange={(v) => set({ note: v })} />
        </>
      );
  }
}

function SizeField({
  value,
  onChange,
}: {
  value: SizeLiteral | undefined;
  onChange: (s: SizeLiteral) => void;
}) {
  const unit = value ? (Object.keys(value)[0] as keyof SizeLiteral) : "pct_portfolio";
  const amount = value ? String(Object.values(value)[0]) : "";
  return (
    <div>
      <label className="block text-xs mb-1" style={{ color: "var(--color-muted)" }}>
        Size
      </label>
      <div className="flex gap-2">
        <select
          className="px-2 py-1.5 rounded-md text-sm flex-1"
          style={{ background: "var(--color-surface-2)", color: "var(--color-text)" }}
          value={unit}
          onChange={(e) => {
            const k = e.target.value as keyof SizeLiteral;
            onChange({ [k]: amount || "0" } as SizeLiteral);
          }}
        >
          <option value="pct_portfolio">% portfolio</option>
          <option value="notional_usd">USD notional</option>
          <option value="base_qty">base qty</option>
        </select>
        <input
          className="px-2 py-1.5 rounded-md text-sm w-24 tabular-nums"
          style={{ background: "var(--color-surface-2)", color: "var(--color-text)" }}
          value={amount}
          onChange={(e) => onChange({ [unit]: e.target.value } as SizeLiteral)}
        />
      </div>
    </div>
  );
}

function Text({
  label,
  value,
  onChange,
  placeholder,
}: {
  label: string;
  value: string;
  onChange: (v: string) => void;
  placeholder?: string;
}) {
  return (
    <div>
      <label className="block text-xs mb-1" style={{ color: "var(--color-muted)" }}>
        {label}
      </label>
      <input
        className="w-full px-2 py-1.5 rounded-md text-sm"
        style={{ background: "var(--color-surface-2)", color: "var(--color-text)" }}
        value={value}
        placeholder={placeholder}
        onChange={(e) => onChange(e.target.value)}
      />
    </div>
  );
}

function NumberField({
  label,
  value,
  onChange,
}: {
  label: string;
  value: number | undefined;
  onChange: (n: number) => void;
}) {
  return (
    <div>
      <label className="block text-xs mb-1" style={{ color: "var(--color-muted)" }}>
        {label}
      </label>
      <input
        type="number"
        className="w-full px-2 py-1.5 rounded-md text-sm tabular-nums"
        style={{ background: "var(--color-surface-2)", color: "var(--color-text)" }}
        value={value ?? ""}
        onChange={(e) => onChange(Number(e.target.value))}
      />
    </div>
  );
}

function Select({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: string;
  options: string[];
  onChange: (v: string) => void;
}) {
  return (
    <div>
      <label className="block text-xs mb-1" style={{ color: "var(--color-muted)" }}>
        {label}
      </label>
      <select
        className="w-full px-2 py-1.5 rounded-md text-sm"
        style={{ background: "var(--color-surface-2)", color: "var(--color-text)" }}
        value={value}
        onChange={(e) => onChange(e.target.value)}
      >
        {options.map((o) => (
          <option key={o} value={o}>
            {o}
          </option>
        ))}
      </select>
    </div>
  );
}
