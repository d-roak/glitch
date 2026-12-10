// Block graph <> Python converter for hourly signal strategies.
//
// Blocks compile to exactly one canonical Python form. Parsing accepts only that form: after parsing, the
// program is regenerated and must match the source line for line, so an edit the blocks cannot represent is
// rejected instead of silently dropped.

export const FIELDS = ["open", "high", "low", "close"] as const
export const INDICATORS = ["highest", "lowest", "mean", "change"] as const
export const COMPARATORS = [">", "<", ">=", "<="] as const
export const SIDES = ["long", "short"] as const
// Bounds keep generated lookbacks inside a sane hourly history (10,000 hours is about 14 months).
export const MAX_BARS = 10_000

export type Field = typeof FIELDS[number]
export type Indicator = typeof INDICATORS[number]
export type Comparator = typeof COMPARATORS[number]
export type Side = typeof SIDES[number]

export type BlockData =
  | { kind: "price"; field: Field; ago: number }
  | { kind: "indicator"; fn: Indicator; field: Field; bars: number }
  | { kind: "number"; value: string }
  | { kind: "compare"; op: Comparator }
  | { kind: "all" }
  | { kind: "any" }
  | { kind: "not" }
  | { kind: "signal"; side: Side }

export type BlockKind = BlockData["kind"]
export type Slot = "a" | "b" | "input" | "inputs" | "trigger"
export type Port = "number" | "boolean"

export interface BlockNode { id: string; position: { x: number; y: number }; data: BlockData }
export interface BlockEdge { id: string; source: string; target: string; targetHandle: Slot }
export interface BlockGraph { name: string; nodes: BlockNode[]; edges: BlockEdge[] }

type Value = Extract<BlockData, { kind: "price" | "indicator" | "number" }>
type Condition =
  | { kind: "compare"; op: Comparator; a: Value; b: Value }
  | { kind: "all" | "any"; items: Condition[] }
  | { kind: "not"; item: Condition }

interface Program { name: string; long: Condition | null; short: Condition | null }

export type CompileResult = { ok: true; source: string } | { ok: false; errors: string[] }
export type ParseResult = { ok: true; graph: BlockGraph } | { ok: false; line: number | null; message: string }

export const DEFAULT_NAME = "Blocks"
const NAME = /^[A-Za-z_][A-Za-z0-9_]*$/
const NUMBER = /^-?\d+(\.\d+)?$/
const RESERVED = new Set(["False", "None", "True", "and", "as", "class", "def", "for", "if", "in", "not", "or", "return"])

export function slots(data: BlockData): { handle: Slot; accepts: Port; many: boolean }[] {
  switch (data.kind) {
    case "price":
    case "indicator":
    case "number": return []
    case "compare": return [{ handle: "a", accepts: "number", many: false }, { handle: "b", accepts: "number", many: false }]
    case "all":
    case "any": return [{ handle: "inputs", accepts: "boolean", many: true }]
    case "not": return [{ handle: "input", accepts: "boolean", many: false }]
    case "signal": return [{ handle: "trigger", accepts: "boolean", many: false }]
    default: return unreachable(data)
  }
}

export function output(data: BlockData): Port | null {
  switch (data.kind) {
    case "price":
    case "indicator":
    case "number": return "number"
    case "compare":
    case "all":
    case "any":
    case "not": return "boolean"
    case "signal": return null
    default: return unreachable(data)
  }
}

export function label(data: BlockData): string {
  switch (data.kind) {
    case "price": return data.ago === 0 ? `${data.field}` : `${data.field} ${data.ago} bars ago`
    case "indicator": return data.fn === "change"
      ? `% change of ${data.field} over ${data.bars} bars`
      : `${data.fn} ${data.field} of last ${data.bars} bars`
    case "number": return data.value
    case "compare": return `a ${data.op} b`
    case "all": return "all true"
    case "any": return "any true"
    case "not": return "not"
    case "signal": return data.side === "long" ? "Long" : "Short"
    default: return unreachable(data)
  }
}

export function dataProblem(data: BlockData): string | null {
  switch (data.kind) {
    case "price":
      if (!FIELDS.includes(data.field)) return `unknown field ${String(data.field)}; use ${FIELDS.join(", ")}`
      return bounded(data.ago, 0) ? null : `bars ago must be a whole number from 0 to ${MAX_BARS}`
    case "indicator":
      if (!INDICATORS.includes(data.fn)) return `unknown indicator ${String(data.fn)}; use ${INDICATORS.join(", ")}`
      if (!FIELDS.includes(data.field)) return `unknown field ${String(data.field)}; use ${FIELDS.join(", ")}`
      return bounded(data.bars, 1) ? null : `bars must be a whole number from 1 to ${MAX_BARS}`
    case "number": return NUMBER.test(data.value) ? null : "number must be a plain decimal such as 0.02 or -1"
    case "compare": return COMPARATORS.includes(data.op) ? null : `unknown comparison; use ${COMPARATORS.join(" ")}`
    case "all":
    case "any":
    case "not": return null
    case "signal": return SIDES.includes(data.side) ? null : "signal side must be long or short"
    default: return unreachable(data)
  }
}

function bounded(value: number, min: number) {
  return Number.isSafeInteger(value) && value >= min && value <= MAX_BARS
}

function unreachable(value: never): never {
  throw new Error(`Unhandled block ${JSON.stringify(value)}`)
}

const title = (node: BlockNode) => `${node.data.kind} block ${node.id}`

// ── Graph → Python ────────────────────────────────────────────────────

export function compileGraph(graph: BlockGraph): CompileResult {
  const program = graphToProgram(graph)
  return "errors" in program ? { ok: false, errors: program.errors } : { ok: true, source: programToPython(program) }
}

function graphToProgram(graph: BlockGraph): Program | { errors: string[] } {
  const errors: string[] = []
  if (!NAME.test(graph.name) || RESERVED.has(graph.name)) errors.push(`Class name "${graph.name}" must be a Python identifier.`)
  const nodes = new Map<string, BlockNode>()
  for (const node of graph.nodes) {
    if (nodes.has(node.id)) errors.push(`Duplicate block id ${node.id}.`)
    nodes.set(node.id, node)
    const problem = dataProblem(node.data)
    if (problem) errors.push(`${title(node)}: ${problem}.`)
  }

  const inputs = new Map<string, Map<Slot, string[]>>()
  for (const edge of graph.edges) {
    const source = nodes.get(edge.source)
    const target = nodes.get(edge.target)
    if (!source || !target) { errors.push(`Connection ${edge.id} points at a missing block.`); continue }
    const slot = slots(target.data).find(({ handle }) => handle === edge.targetHandle)
    if (!slot) { errors.push(`${title(target)} has no input named ${edge.targetHandle}.`); continue }
    if (output(source.data) !== slot.accepts) {
      errors.push(`${title(target)} input ${slot.handle} needs a ${slot.accepts}, but ${title(source)} gives ${output(source.data) ?? "nothing"}.`)
      continue
    }
    const bySlot = inputs.get(target.id) ?? new Map<Slot, string[]>()
    bySlot.set(slot.handle, [...bySlot.get(slot.handle) ?? [], source.id])
    inputs.set(target.id, bySlot)
  }

  const reached = new Set<string>()
  const visiting = new Set<string>()
  function connected(node: BlockNode, handle: Slot): BlockNode[] {
    return (inputs.get(node.id)?.get(handle) ?? []).map(id => nodes.get(id)).filter(item => item !== undefined)
  }
  function one(node: BlockNode, handle: Slot): BlockNode | null {
    const found = connected(node, handle)
    if (found.length !== 1) {
      errors.push(`${title(node)} needs exactly one connection on input ${handle}; it has ${found.length}.`)
      return null
    }
    return found[0]
  }
  function value(node: BlockNode): Value | null {
    reached.add(node.id)
    const data = node.data
    return data.kind === "price" || data.kind === "indicator" || data.kind === "number" ? data : null
  }
  function condition(node: BlockNode): Condition | null {
    if (visiting.has(node.id)) { errors.push(`${title(node)} is part of a loop. Blocks must flow one way into a signal.`); return null }
    visiting.add(node.id)
    reached.add(node.id)
    try {
      const data = node.data
      switch (data.kind) {
        case "compare": {
          const a = one(node, "a"), b = one(node, "b")
          const left = a && value(a), right = b && value(b)
          return left && right ? { kind: "compare", op: data.op, a: left, b: right } : null
        }
        case "all":
        case "any": {
          const found = connected(node, "inputs")
          if (found.length < 2) { errors.push(`${title(node)} needs at least two inputs; it has ${found.length}.`); return null }
          const items = found.map(condition)
          return items.every(item => item !== null) ? { kind: data.kind, items } : null
        }
        case "not": {
          const input = one(node, "input")
          const item = input && condition(input)
          return item ? { kind: "not", item } : null
        }
        default: return null
      }
    } finally {
      visiting.delete(node.id)
    }
  }

  const sides: Record<Side, Condition | null> = { long: null, short: null }
  for (const side of SIDES) {
    const signals = graph.nodes.filter(node => node.data.kind === "signal" && node.data.side === side)
    if (signals.length > 1) errors.push(`Use one ${side} signal block; found ${signals.length}.`)
    const signal = signals[0]
    if (!signal) continue
    reached.add(signal.id)
    const trigger = one(signal, "trigger")
    sides[side] = trigger && condition(trigger)
  }
  for (const node of graph.nodes) {
    if (!reached.has(node.id)) errors.push(`${title(node)} is not connected to a signal.`)
  }
  return errors.length ? { errors: [...new Set(errors)] } : { name: graph.name, ...sides }
}

const prec = (condition: Condition) => condition.kind === "any" ? 1 : condition.kind === "all" ? 2 : condition.kind === "not" ? 3 : 4

function conditionText(condition: Condition, min: number): string {
  let text: string
  switch (condition.kind) {
    case "compare": text = `${valueText(condition.a)} ${condition.op} ${valueText(condition.b)}`; break
    case "all": text = condition.items.map(item => conditionText(item, 2)).join(" and "); break
    case "any": text = condition.items.map(item => conditionText(item, 1)).join(" or "); break
    case "not": text = `not ${conditionText(condition.item, 3)}`; break
    default: return unreachable(condition)
  }
  return prec(condition) < min ? `(${text})` : text
}

function price(field: Field, ago: number) {
  return ago === 0 ? `candle.${field}` : `candles[i - ${ago}].${field}`
}

function valueText(value: Value): string {
  switch (value.kind) {
    case "price": return price(value.field, value.ago)
    case "number": return `Decimal("${value.value}")`
    case "indicator": {
      const window = `bar.${value.field} for bar in candles[i - ${value.bars}:i]`
      switch (value.fn) {
        case "highest": return `max(${window})`
        case "lowest": return `min(${window})`
        case "mean": return `sum(${window}) / ${value.bars}`
        case "change": return `(candle.${value.field} - ${price(value.field, value.bars)}) / ${price(value.field, value.bars)}`
        default: return unreachable(value.fn)
      }
    }
    default: return unreachable(value)
  }
}

function lookback(condition: Condition | null): number {
  if (!condition) return 0
  switch (condition.kind) {
    case "compare": return Math.max(...[condition.a, condition.b].map(value =>
      value.kind === "price" ? value.ago : value.kind === "indicator" ? value.bars : 0))
    case "all":
    case "any": return Math.max(...condition.items.map(lookback))
    case "not": return lookback(condition.item)
    default: return unreachable(condition)
  }
}

function programToPython(program: Program): string {
  const warmup = Math.max(lookback(program.long), lookback(program.short))
  return [
    "from array import array",
    "from decimal import Decimal",
    "",
    "",
    `class ${program.name}:`,
    "    def signal(self, batch, params):",
    "        batch.validate_closes()",
    "        candles = batch.candles",
    "        signals = array(\"b\")",
    "        for i, candle in enumerate(candles):",
    ...warmup ? [
      `            if i < ${warmup}:`,
      "                signals.append(0)",
      "                continue",
    ] : [],
    `            long = ${program.long ? conditionText(program.long, 0) : "False"}`,
    `            short = ${program.short ? conditionText(program.short, 0) : "False"}`,
    "            signals.append(1 if long and not short else -1 if short and not long else 0)",
    "        return signals",
    "",
  ].join("\n")
}

// ── Python → graph ────────────────────────────────────────────────────

type Token = { type: "name" | "int" | "string" | "op"; text: string }

class ParseFailure extends Error {}

function tokenize(text: string): Token[] {
  const tokens: Token[] = []
  const pattern = /\s*(?:([A-Za-z_]\w*)|(\d+)|"([^"\\]*)"|(>=|<=|[-()[\].:,/<>]))/y
  let index = 0
  while (index < text.length) {
    if (/^\s*$/.test(text.slice(index))) break
    pattern.lastIndex = index
    const match = pattern.exec(text)
    if (!match) throw new ParseFailure(`unexpected text "${text.slice(index).trim().slice(0, 20)}"`)
    if (match[1] !== undefined) tokens.push({ type: "name", text: match[1] })
    else if (match[2] !== undefined) tokens.push({ type: "int", text: match[2] })
    else if (match[3] !== undefined) tokens.push({ type: "string", text: match[3] })
    else tokens.push({ type: "op", text: match[4] })
    index = pattern.lastIndex
  }
  return tokens
}

function parseCondition(text: string): Condition | null {
  if (text === "False") return null
  const tokens = tokenize(text)
  let at = 0
  const peek = () => tokens[at]?.text
  function expect(text: string) {
    if (tokens[at]?.text !== text) throw new ParseFailure(`expected "${text}" but found ${tokens[at] ? `"${tokens[at].text}"` : "the end of the line"}`)
    at += 1
  }
  function int(min: number) {
    const token = tokens[at]
    const value = token?.type === "int" ? Number(token.text) : NaN
    if (!bounded(value, min)) throw new ParseFailure(`expected a whole number from ${min} to ${MAX_BARS}`)
    at += 1
    return value
  }
  function field(): Field {
    const name = tokens[at]?.text
    const found = FIELDS.find(item => item === name)
    if (!found) throw new ParseFailure(`expected a candle field (${FIELDS.join(", ")})`)
    at += 1
    return found
  }
  function lagged(): { field: Field; ago: number } {
    if (peek() === "candle") { expect("candle"); expect("."); return { field: field(), ago: 0 } }
    expect("candles"); expect("["); expect("i"); expect("-")
    const ago = int(1)
    expect("]"); expect(".")
    return { field: field(), ago }
  }
  function window(): { field: Field; bars: number } {
    expect("("); expect("bar"); expect(".")
    const name = field()
    expect("for"); expect("bar"); expect("in"); expect("candles"); expect("["); expect("i"); expect("-")
    const bars = int(1)
    expect(":"); expect("i"); expect("]"); expect(")")
    return { field: name, bars }
  }
  function value(): Value {
    const head = peek()
    if (head === "candle" || head === "candles") return { kind: "price", ...lagged() }
    if (head === "max" || head === "min") {
      at += 1
      return { kind: "indicator", fn: head === "max" ? "highest" : "lowest", ...window() }
    }
    if (head === "sum") {
      at += 1
      const found = window()
      expect("/")
      if (int(1) !== found.bars) throw new ParseFailure("a mean must divide by its window length")
      return { kind: "indicator", fn: "mean", ...found }
    }
    if (head === "Decimal") {
      expect("Decimal"); expect("(")
      const token = tokens[at]
      if (token?.type !== "string" || !NUMBER.test(token.text)) throw new ParseFailure("Decimal needs a plain decimal string such as \"0.02\"")
      at += 1
      expect(")")
      return { kind: "number", value: token.text }
    }
    if (head === "(") {
      expect("(")
      const now = lagged()
      expect("-")
      const base = lagged()
      expect(")")
      if (now.ago !== 0 || base.ago === 0 || base.field !== now.field) throw new ParseFailure("a % change compares the current bar with the same field N bars ago")
      expect("/")
      const divisor = lagged()
      if (divisor.field !== base.field || divisor.ago !== base.ago) throw new ParseFailure("a % change divides by the same past value")
      return { kind: "indicator", fn: "change", field: now.field, bars: base.ago }
    }
    throw new ParseFailure(`expected a price, indicator or Decimal number but found ${head ? `"${head}"` : "the end of the line"}`)
  }
  function compare(): Condition {
    const a = value()
    const op = COMPARATORS.find(item => item === peek())
    if (!op) throw new ParseFailure(`expected one of ${COMPARATORS.join(" ")}`)
    at += 1
    return { kind: "compare", op, a, b: value() }
  }
  function unary(): Condition {
    if (peek() === "not") { at += 1; return { kind: "not", item: unary() } }
    if (peek() === "(") {
      const start = at
      try { return compare() } catch (error) {
        if (!(error instanceof ParseFailure)) throw error
        at = start
      }
      expect("(")
      const inner = any()
      expect(")")
      return inner
    }
    return compare()
  }
  function chain(kind: "all" | "any", word: string, next: () => Condition): Condition {
    const items = [next()]
    while (peek() === word) { at += 1; items.push(next()) }
    return items.length === 1 ? items[0] : { kind, items }
  }
  const all = () => chain("all", "and", unary)
  const any = () => chain("any", "or", all)
  const result = any()
  if (at !== tokens.length) throw new ParseFailure(`unexpected "${tokens[at].text}" after the condition`)
  return result
}

const lines = (source: string) => source.replace(/\r\n?/g, "\n").replace(/\s+$/, "").split("\n").map(line => line.trimEnd())

export function parsePython(source: string): ParseResult {
  const text = lines(source)
  const find = (pattern: RegExp) => {
    const index = text.findIndex(line => pattern.test(line))
    return index < 0 ? null : { index, match: pattern.exec(text[index]) as RegExpExecArray }
  }
  const name = find(/^class ([A-Za-z_]\w*):$/)
  const long = find(/^ {12}long = (.+)$/)
  const short = find(/^ {12}short = (.+)$/)
  if (!name || !long || !short) {
    return { ok: false, line: null, message: "Blocks read only code generated from blocks: a class with `long = …` and `short = …` rules inside signal()." }
  }
  let program: Program
  let current = long
  try {
    const parsedLong = parseCondition(long.match[1])
    current = short
    program = { name: name.match[1], long: parsedLong, short: parseCondition(short.match[1]) }
  } catch (error) {
    if (!(error instanceof ParseFailure)) throw error
    return { ok: false, line: current.index + 1, message: `Line ${current.index + 1}: ${error.message}.` }
  }
  if (RESERVED.has(program.name)) return { ok: false, line: name.index + 1, message: `Line ${name.index + 1}: class name ${program.name} is reserved.` }
  const expected = lines(programToPython(program))
  const differs = Array.from({ length: Math.max(expected.length, text.length) }, (_, index) => index)
    .find(index => expected[index] !== text[index])
  if (differs !== undefined) {
    return {
      ok: false, line: differs + 1,
      message: `Line ${differs + 1} differs from the block form. Expected: ${expected[differs]?.trim() || "(no line)"}`,
    }
  }
  return { ok: true, graph: programToGraph(program) }
}

// Columns run right to left from the signals; each column stacks its blocks top to bottom.
const COLUMN = 260
const ROW = 120

function programToGraph(program: Program): BlockGraph {
  const nodes: BlockNode[] = []
  const edges: BlockEdge[] = []
  const rows = new Map<number, number>()
  function add(data: BlockData, depth: number) {
    const row = rows.get(depth) ?? 0
    rows.set(depth, row + 1)
    const node: BlockNode = { id: `n${nodes.length + 1}`, position: { x: -depth * COLUMN, y: row * ROW }, data }
    nodes.push(node)
    return node.id
  }
  function link(source: string, target: string, targetHandle: Slot) {
    edges.push({ id: `e${edges.length + 1}`, source, target, targetHandle })
  }
  function condition(item: Condition, depth: number): string {
    switch (item.kind) {
      case "compare": {
        const id = add({ kind: "compare", op: item.op }, depth)
        link(add(item.a, depth + 1), id, "a")
        link(add(item.b, depth + 1), id, "b")
        return id
      }
      case "all":
      case "any": {
        const id = add({ kind: item.kind }, depth)
        for (const child of item.items) link(condition(child, depth + 1), id, "inputs")
        return id
      }
      case "not": {
        const id = add({ kind: "not" }, depth)
        link(condition(item.item, depth + 1), id, "input")
        return id
      }
      default: return unreachable(item)
    }
  }
  for (const side of SIDES) {
    const rule = program[side]
    if (!rule) continue
    const signal = add({ kind: "signal", side }, 0)
    link(condition(rule, 1), signal, "trigger")
  }
  const shift = Math.max(0, ...nodes.map(node => -node.position.x))
  for (const node of nodes) node.position.x += shift
  return { name: program.name, nodes, edges }
}

export const STARTER_SOURCE = programToPython({
  name: DEFAULT_NAME,
  long: { kind: "compare", op: ">", a: { kind: "price", field: "close", ago: 0 }, b: { kind: "indicator", fn: "highest", field: "high", bars: 24 } },
  short: { kind: "compare", op: "<", a: { kind: "price", field: "close", ago: 0 }, b: { kind: "indicator", fn: "lowest", field: "low", bars: 24 } },
})
