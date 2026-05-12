// Strategy-graph types — TypeScript mirror of `engine/src/graph.rs`.
// Kept in lockstep with `docs/architecture/strategy-graph.md`. Numeric
// fields serialize as strings to round-trip Rust's `Decimal`.

export type NodeKind = "source" | "indicator" | "condition" | "action" | "timer" | "var";

export type VenueChoice = "auto" | "binance" | "polymarket" | "uniswap";

export type SourceField = "price" | "bid" | "ask" | "mid" | "volume" | "funding_rate";

export type Side = "buy" | "sell";

export type Schedule =
  | { type: "on_event" }
  | { type: "on_interval"; every: string }
  | { type: "on_timer" };

export type RiskEnvelope = {
  max_notional_pct_portfolio?: string;
  max_leverage?: number;
  max_concurrent_positions?: number;
  max_orders_per_minute?: number;
  stop_loss_pct?: string;
  take_profit_pct?: string;
  cooldown_seconds?: number;
};

export type SourceNodeData = {
  kind: "source";
  venue: VenueChoice;
  asset?: string;
  market?: { slug: string; outcome: string };
  field: SourceField;
};

export type IndicatorFn =
  | "sma"
  | "ema"
  | "rolling_max"
  | "rolling_min"
  | "pct_change"
  | "pct_change_from"
  | "zscore";

export type IndicatorNodeData = {
  kind: "indicator";
  fn: IndicatorFn;
  window?: string;
  // `input` and `ref` are populated from edges, not stored locally.
};

export type ConditionOp =
  | "lt"
  | "gt"
  | "between"
  | "crosses_above"
  | "crosses_below"
  | "crossover"
  | "and"
  | "or"
  | "not";

export type ConditionNodeData = {
  kind: "condition";
  op: ConditionOp;
  value?: string;
  low?: string;
  high?: string;
};

export type ActionVariant =
  | "open_position"
  | "close_position"
  | "place_order"
  | "cancel_all"
  | "set_stop"
  | "set_take_profit";

export type SizeLiteral =
  | { pct_portfolio: string }
  | { notional_usd: string }
  | { base_qty: string };

export type ActionNodeData = {
  kind: "action";
  action: ActionVariant;
  side?: Side;
  asset?: string;
  size?: SizeLiteral;
  leverage?: number;
  limit?: string;
  pct?: string;
};

export type TimerFn = "every" | "at" | "after";

export type TimerNodeData = {
  kind: "timer";
  fn: TimerFn;
  interval?: string;
  time?: string;
  delay?: string;
};

export type VarNodeData = {
  kind: "var";
  initial: string;
  note?: string;
};

export type AnyNodeData =
  | SourceNodeData
  | IndicatorNodeData
  | ConditionNodeData
  | ActionNodeData
  | TimerNodeData
  | VarNodeData;

export type BuilderNode = {
  id: string;
  position: { x: number; y: number };
  data: AnyNodeData;
};

export type BuilderEdge = {
  id: string;
  source: string;
  target: string;
  targetHandle: string; // the named input slot on the target node
};

export type BuilderState = {
  name: string;
  schedule: Schedule;
  risk: RiskEnvelope;
  nodes: BuilderNode[];
  edges: BuilderEdge[];
};

// ── Palette ────────────────────────────────────────────────────────────

export type PaletteEntry = {
  kind: NodeKind;
  label: string;
  defaultData: AnyNodeData;
};

export const PALETTE: ReadonlyArray<{ group: string; entries: PaletteEntry[] }> = [
  {
    group: "Sources",
    entries: [
      {
        kind: "source",
        label: "Asset price",
        defaultData: { kind: "source", venue: "auto", asset: "BTC", field: "price" },
      },
      {
        kind: "source",
        label: "Prediction market",
        defaultData: {
          kind: "source",
          venue: "polymarket",
          market: { slug: "", outcome: "yes" },
          field: "ask",
        },
      },
    ],
  },
  {
    group: "Indicators",
    entries: [
      { kind: "indicator", label: "SMA", defaultData: { kind: "indicator", fn: "sma", window: "5m" } },
      { kind: "indicator", label: "EMA", defaultData: { kind: "indicator", fn: "ema", window: "5m" } },
      {
        kind: "indicator",
        label: "Rolling max",
        defaultData: { kind: "indicator", fn: "rolling_max", window: "1h" },
      },
      {
        kind: "indicator",
        label: "Rolling min",
        defaultData: { kind: "indicator", fn: "rolling_min", window: "1h" },
      },
      {
        kind: "indicator",
        label: "Percent change",
        defaultData: { kind: "indicator", fn: "pct_change", window: "5m" },
      },
      {
        kind: "indicator",
        label: "Percent change from",
        defaultData: { kind: "indicator", fn: "pct_change_from" },
      },
      { kind: "indicator", label: "Z-score", defaultData: { kind: "indicator", fn: "zscore", window: "1h" } },
    ],
  },
  {
    group: "Conditions",
    entries: [
      { kind: "condition", label: "Less than", defaultData: { kind: "condition", op: "lt", value: "0" } },
      { kind: "condition", label: "Greater than", defaultData: { kind: "condition", op: "gt", value: "0" } },
      {
        kind: "condition",
        label: "Between",
        defaultData: { kind: "condition", op: "between", low: "0", high: "1" },
      },
      {
        kind: "condition",
        label: "Crosses above",
        defaultData: { kind: "condition", op: "crosses_above", value: "0" },
      },
      {
        kind: "condition",
        label: "Crosses below",
        defaultData: { kind: "condition", op: "crosses_below", value: "0" },
      },
      { kind: "condition", label: "Crossover", defaultData: { kind: "condition", op: "crossover" } },
      { kind: "condition", label: "And", defaultData: { kind: "condition", op: "and" } },
      { kind: "condition", label: "Or", defaultData: { kind: "condition", op: "or" } },
      { kind: "condition", label: "Not", defaultData: { kind: "condition", op: "not" } },
    ],
  },
  {
    group: "Actions",
    entries: [
      {
        kind: "action",
        label: "Open position",
        defaultData: {
          kind: "action",
          action: "open_position",
          side: "buy",
          asset: "BTC",
          size: { pct_portfolio: "0.05" },
          leverage: 1,
        },
      },
      {
        kind: "action",
        label: "Close position",
        defaultData: { kind: "action", action: "close_position", asset: "BTC" },
      },
      {
        kind: "action",
        label: "Place limit order",
        defaultData: {
          kind: "action",
          action: "place_order",
          side: "buy",
          asset: "BTC",
          size: { pct_portfolio: "0.05" },
          limit: "0",
        },
      },
      { kind: "action", label: "Cancel all", defaultData: { kind: "action", action: "cancel_all" } },
      { kind: "action", label: "Set stop loss", defaultData: { kind: "action", action: "set_stop", pct: "0.08" } },
      {
        kind: "action",
        label: "Set take profit",
        defaultData: { kind: "action", action: "set_take_profit", pct: "0.15" },
      },
    ],
  },
  {
    group: "Timers",
    entries: [
      { kind: "timer", label: "Every", defaultData: { kind: "timer", fn: "every", interval: "1m" } },
      { kind: "timer", label: "At time", defaultData: { kind: "timer", fn: "at", time: "12:00" } },
      { kind: "timer", label: "After", defaultData: { kind: "timer", fn: "after", delay: "30s" } },
    ],
  },
  {
    group: "State",
    entries: [
      { kind: "var", label: "Variable", defaultData: { kind: "var", initial: "0" } },
    ],
  },
];

// ── Input-slot specs ───────────────────────────────────────────────────

/**
 * The named input slots a node exposes (left-side target handles).
 * Drives Inspector rendering and graph serialization.
 */
export function inputSlots(data: AnyNodeData): string[] {
  switch (data.kind) {
    case "source":
      return [];
    case "indicator":
      return data.fn === "pct_change_from" ? ["input", "ref"] : ["input"];
    case "condition":
      switch (data.op) {
        case "crossover":
          return ["a", "b"];
        case "and":
        case "or":
          return ["inputs"];
        case "not":
          return ["input"];
        default:
          return ["input"];
      }
    case "action":
      return ["trigger"];
    case "timer":
      return data.fn === "after" ? ["condition"] : [];
    case "var":
      return [];
  }
}

/** Whether downstream consumers can use this node as a numeric input. */
export function producesNumeric(data: AnyNodeData): boolean {
  return data.kind === "source" || data.kind === "indicator" || data.kind === "var";
}

/** Whether this node can be used as an `action.trigger`. */
export function isTriggerable(data: AnyNodeData): boolean {
  return data.kind === "condition" || data.kind === "timer";
}

// ── Serialization ──────────────────────────────────────────────────────

/**
 * Build the canonical strategy-graph JSON document the API consumes.
 * Edges populate the named input slots; unconnected slots are omitted
 * (the validator will reject them server-side).
 */
export function toStrategyGraph(state: BuilderState): Record<string, unknown> {
  const edgesByTarget = new Map<string, Map<string, string[]>>();
  for (const e of state.edges) {
    const slots = edgesByTarget.get(e.target) ?? new Map<string, string[]>();
    const list = slots.get(e.targetHandle) ?? [];
    list.push(e.source);
    slots.set(e.targetHandle, list);
    edgesByTarget.set(e.target, slots);
  }

  const nodes = state.nodes.map((n) => {
    const slots = edgesByTarget.get(n.id) ?? new Map<string, string[]>();
    return serializeNode(n, slots);
  });

  return {
    schema_version: "1.0.0",
    name: state.name,
    schedule: state.schedule,
    risk: stripUndefined(state.risk),
    nodes,
  };
}

function serializeNode(node: BuilderNode, slots: Map<string, string[]>): Record<string, unknown> {
  const base: Record<string, unknown> = { id: node.id, kind: node.data.kind };
  switch (node.data.kind) {
    case "source": {
      const d = node.data;
      const out: Record<string, unknown> = { ...base, venue: d.venue, field: d.field };
      if (d.market) out.market = d.market;
      else if (d.asset !== undefined) out.asset = d.asset;
      return out;
    }
    case "indicator": {
      const d = node.data;
      const out: Record<string, unknown> = { ...base, fn: d.fn };
      const input = slots.get("input")?.[0];
      if (input) out.input = input;
      if (d.fn === "pct_change_from") {
        const ref = slots.get("ref")?.[0];
        if (ref) out.ref = ref;
      } else if (d.window) {
        out.window = d.window;
      }
      return out;
    }
    case "condition": {
      const d = node.data;
      const out: Record<string, unknown> = { ...base, op: d.op };
      switch (d.op) {
        case "lt":
        case "gt":
        case "crosses_above":
        case "crosses_below": {
          const input = slots.get("input")?.[0];
          if (input) out.input = input;
          if (d.value !== undefined) out.value = d.value;
          break;
        }
        case "between": {
          const input = slots.get("input")?.[0];
          if (input) out.input = input;
          if (d.low !== undefined) out.low = d.low;
          if (d.high !== undefined) out.high = d.high;
          break;
        }
        case "crossover": {
          const a = slots.get("a")?.[0];
          const b = slots.get("b")?.[0];
          if (a) out.a = a;
          if (b) out.b = b;
          break;
        }
        case "and":
        case "or": {
          const inputs = slots.get("inputs") ?? [];
          out.inputs = inputs;
          break;
        }
        case "not": {
          const input = slots.get("input")?.[0];
          if (input) out.input = input;
          break;
        }
      }
      return out;
    }
    case "action": {
      const d = node.data;
      const trigger = slots.get("trigger")?.[0];
      const out: Record<string, unknown> = { ...base };
      if (trigger) out.trigger = trigger;
      out.action = d.action;
      switch (d.action) {
        case "open_position":
          if (d.side) out.side = d.side;
          if (d.asset !== undefined) out.asset = d.asset;
          if (d.size) out.size = d.size;
          if (d.leverage !== undefined) out.leverage = d.leverage;
          break;
        case "close_position":
          if (d.asset !== undefined) out.asset = d.asset;
          break;
        case "place_order":
          if (d.side) out.side = d.side;
          if (d.asset !== undefined) out.asset = d.asset;
          if (d.size) out.size = d.size;
          if (d.limit !== undefined) out.limit = d.limit;
          break;
        case "cancel_all":
          break;
        case "set_stop":
        case "set_take_profit":
          if (d.pct !== undefined) out.pct = d.pct;
          break;
      }
      return out;
    }
    case "timer": {
      const d = node.data;
      const out: Record<string, unknown> = { ...base, fn: d.fn };
      if (d.fn === "every" && d.interval !== undefined) out.interval = d.interval;
      if (d.fn === "at" && d.time !== undefined) out.time = d.time;
      if (d.fn === "after") {
        const condition = slots.get("condition")?.[0];
        if (condition) out.condition = condition;
        if (d.delay !== undefined) out.delay = d.delay;
      }
      return out;
    }
    case "var": {
      const d = node.data;
      const out: Record<string, unknown> = { ...base, initial: d.initial };
      if (d.note !== undefined) out.note = d.note;
      return out;
    }
  }
}

function stripUndefined<T extends Record<string, unknown>>(o: T): Partial<T> {
  const out: Partial<T> = {};
  for (const k of Object.keys(o) as Array<keyof T>) {
    if (o[k] !== undefined && o[k] !== "") out[k] = o[k];
  }
  return out;
}

// ── Defaults ───────────────────────────────────────────────────────────

export function emptyState(name = "untitled-strategy"): BuilderState {
  return {
    name,
    schedule: { type: "on_event" },
    risk: {
      max_notional_pct_portfolio: "0.05",
      max_leverage: 1,
      max_concurrent_positions: 1,
    },
    nodes: [],
    edges: [],
  };
}

let counter = 0;
export function newId(prefix: string): string {
  counter += 1;
  return `${prefix}_${counter}_${Math.random().toString(36).slice(2, 6)}`;
}
