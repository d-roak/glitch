import { completeFromList, ifNotIn, snippetCompletion, type Completion, type CompletionContext } from "@codemirror/autocomplete"
import { globalCompletion, localCompletionSource, pythonLanguage } from "@codemirror/lang-python"
import type { Diagnostic } from "@codemirror/lint"
import type { EditorState } from "@codemirror/state"

export const STDLIB = ["array", "decimal", "math", "statistics", "itertools", "functools", "collections", "bisect", "operator"] as const

export const STRATEGY_API = {
  Batch: {
    candles: ["Sequence[Candle]", "Hourly candles in chronological order."],
    funding: ["Sequence[Funding]", "Funding events available in this evaluation."],
    validate_closes: ["() -> None", "Raise ValueError if any close is nonpositive or nonfinite."],
  },
  Candle: {
    start_ms: ["int", "Inclusive candle start, UTC milliseconds."],
    end_ms: ["int", "Exclusive candle end, UTC milliseconds."],
    open: ["Decimal", "First price of the candle."],
    high: ["Decimal", "Highest price of the candle."],
    low: ["Decimal", "Lowest price of the candle."],
    close: ["Decimal", "Last price of the candle."],
  },
  Funding: {
    time_ms: ["int", "UTC milliseconds of the funding event."],
    rate: ["Decimal", "Funding rate as a decimal fraction."],
  },
} as const

const globals: Completion[] = [
  { label: "batch", detail: "Batch", info: "Read-only candles and funding passed to signal." },
  { label: "params", detail: "dict[str, JSONValue] | None", info: "User-supplied JSON parameters passed to signal." },
  { label: "array", detail: "array(typecode, initializer=())", info: "Import from array. Return one array('b') value per candle using -1, 0, or 1." },
  snippetCompletion("from array import array\n\nclass ${Strategy}:\n    def signal(self, batch, params):\n        return array(\"b\", [0] * len(batch.candles))\n", {
    label: "strategy", detail: "Strategy skeleton", type: "keyword",
  }),
]

function members(type: keyof typeof STRATEGY_API): Completion[] {
  return Object.entries(STRATEGY_API[type]).map(([label, [detail, info]]) => ({
    label, detail, info, type: detail.startsWith("(") ? "method" : "property",
  }))
}

const batchMembers = completeFromList(members("Batch"))
const candleMembers = completeFromList(members("Candle"))
const fundingMembers = completeFromList(members("Funding"))
const modules = completeFromList(STDLIB.map(label => ({ label, type: "namespace" })))
const globalOptions = completeFromList(globals)

const importPrefix = /^\s*(?:from|import)\s+\w*$/

function linePrefix(context: CompletionContext) {
  const { text, from } = context.state.doc.lineAt(context.pos)
  return text.slice(0, context.pos - from)
}

export const strategyCompletion = ifNotIn(["String", "FormatString", "Comment"], (context: CompletionContext) => {
  const prefix = linePrefix(context)
  if (importPrefix.test(prefix)) return modules(context)
  if (/\bbatch\.candles\[[^\]\n]+\]\.\w*$/.test(prefix)) return candleMembers(context)
  if (/\bbatch\.funding\[[^\]\n]+\]\.\w*$/.test(prefix)) return fundingMembers(context)
  if (/\bbatch\.\w*$/.test(prefix)) return batchMembers(context)
  const member = /\b(\w+)\.\w*$/.exec(prefix)
  if (member?.[1] === "candle") return candleMembers(context)
  if (member?.[1] === "funding") return fundingMembers(context)
  if (/\.\w*$/.test(prefix)) return null
  return globalOptions(context)
})

export const strategyCompletions = [
  strategyCompletion,
  ...[globalCompletion, localCompletionSource].map(source =>
    (context: CompletionContext) => importPrefix.test(linePrefix(context)) ? null : source(context)),
]

export function syntaxDiagnostics(state: EditorState): Diagnostic[] {
  const diagnostics: Diagnostic[] = []
  pythonLanguage.parser.parse(state.doc.toString()).iterate({
    enter({ type, from, to }) {
      if (type.isError) diagnostics.push({ from, to, severity: "error", message: "Incomplete or invalid Python syntax." })
    },
  })
  return diagnostics
}
