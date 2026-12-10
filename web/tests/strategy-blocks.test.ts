import assert from "node:assert/strict"
import test from "node:test"
import { compileGraph, parsePython, STARTER_SOURCE, type BlockData, type BlockEdge, type BlockGraph, type Slot } from "../src/lib/strategy-blocks.ts"

function graph(nodes: Record<string, BlockData>, edges: [string, string, Slot][], name = "Blocks"): BlockGraph {
  return {
    name,
    nodes: Object.entries(nodes).map(([id, data]) => ({ id, position: { x: 0, y: 0 }, data })),
    edges: edges.map(([source, target, targetHandle], index): BlockEdge => ({ id: `e${index}`, source, target, targetHandle })),
  }
}

function compiled(input: BlockGraph) {
  const result = compileGraph(input)
  assert.ok(result.ok, JSON.stringify(result))
  return result.source
}

function parsed(source: string) {
  const result = parsePython(source)
  assert.ok(result.ok, JSON.stringify(result))
  return result.graph
}

function rejected(input: BlockGraph, pattern: RegExp) {
  const result = compileGraph(input)
  assert.equal(result.ok, false)
  if (!result.ok) assert.ok(result.errors.some(error => pattern.test(error)), result.errors.join("\n"))
}

const close: BlockData = { kind: "price", field: "close", ago: 0 }

test("code to blocks to code is the identity for every block kind", () => {
  const source = compiled(graph({
    long: { kind: "signal", side: "long" },
    short: { kind: "signal", side: "short" },
    and: { kind: "all" }, or: { kind: "any" }, not: { kind: "not" },
    breakout: { kind: "compare", op: ">" }, close1: close, high: { kind: "indicator", fn: "highest", field: "high", bars: 24 },
    trend: { kind: "compare", op: ">=" }, mean: { kind: "indicator", fn: "mean", field: "close", bars: 48 }, lag: { kind: "price", field: "open", ago: 3 },
    drop: { kind: "compare", op: "<" }, change: { kind: "indicator", fn: "change", field: "close", bars: 6 }, limit: { kind: "number", value: "-0.05" },
    low: { kind: "compare", op: "<=" }, close2: close, min: { kind: "indicator", fn: "lowest", field: "low", bars: 12 },
  }, [
    ["and", "long", "trigger"], ["breakout", "and", "inputs"], ["or", "and", "inputs"],
    ["close1", "breakout", "a"], ["high", "breakout", "b"],
    ["trend", "or", "inputs"], ["not", "or", "inputs"], ["mean", "trend", "a"], ["lag", "trend", "b"],
    ["drop", "not", "input"], ["change", "drop", "a"], ["limit", "drop", "b"],
    ["low", "short", "trigger"], ["close2", "low", "a"], ["min", "low", "b"],
  ]))
  assert.match(source, /^ {12}if i < 48:$/m)
  assert.match(source, /long = candle\.close > max\(bar\.high for bar in candles\[i - 24:i\]\) and \(sum\(bar\.close for bar in candles\[i - 48:i\]\) \/ 48 >= candles\[i - 3\]\.open or not \(candle\.close - candles\[i - 6\]\.close\) \/ candles\[i - 6\]\.close < Decimal\("-0\.05"\)\)$/m)
  assert.equal(compiled(parsed(source)), source)
})

test("the starter opens as blocks and missing signals compile flat", () => {
  assert.equal(compiled(parsed(STARTER_SOURCE)), STARTER_SOURCE)
  const flat = compiled(graph({}, []))
  assert.match(flat, /long = False\n {12}short = False/)
  assert.doesNotMatch(flat, /if i </)
  assert.equal(parsed(flat).nodes.length, 0)
})

test("rejects graphs that cannot become one signal expression", () => {
  rejected(graph({ long: { kind: "signal", side: "long" } }, []), /needs exactly one connection on input trigger/)
  rejected(graph({ long: { kind: "signal", side: "long" }, x: close }, [["x", "long", "trigger"]]), /needs a boolean, but price block x gives number/)
  rejected(graph({ long: { kind: "signal", side: "long" }, a: { kind: "not" }, b: { kind: "not" } },
    [["a", "long", "trigger"], ["b", "a", "input"], ["a", "b", "input"]]), /part of a loop/)
  rejected(graph({ x: close }, []), /price block x is not connected to a signal/)
  rejected(graph({ a: { kind: "signal", side: "long" }, b: { kind: "signal", side: "long" } }, []), /one long signal block; found 2/)
  rejected(graph({ long: { kind: "signal", side: "long" }, and: { kind: "all" }, c: { kind: "compare", op: ">" }, x: close, y: close },
    [["and", "long", "trigger"], ["c", "and", "inputs"], ["x", "c", "a"], ["y", "c", "b"]]), /at least two inputs; it has 1/)
  rejected(graph({ x: { kind: "indicator", fn: "mean", field: "close", bars: 0 } }, []), /bars must be a whole number from 1/)
  rejected(graph({ x: { kind: "number", value: "1e3" } }, []), /plain decimal/)
  rejected(graph({ x: close }, [["x", "missing", "a"]]), /missing block/)
  rejected(graph({}, [], "class"), /must be a Python identifier/)
})

test("rejects Python the blocks cannot represent and names the line", () => {
  const notBlocks = parsePython("from array import array\n\nclass Flat:\n    def signal(self, batch, params):\n        return array(\"b\", [0] * len(batch.candles))\n")
  assert.deepEqual(notBlocks.ok ? null : notBlocks.line, null)

  const extra = parsePython(STARTER_SOURCE.replace("        return signals", "        signals[0] = 1\n        return signals"))
  assert.equal(extra.ok ? null : extra.line, 17)

  const warmup = parsePython(STARTER_SOURCE.replace("if i < 24:", "if i < 30:"))
  assert.equal(warmup.ok ? null : warmup.line, 11)

  const mean = parsePython(STARTER_SOURCE.replace("max(bar.high for bar in candles[i - 24:i])", "sum(bar.high for bar in candles[i - 24:i]) / 12"))
  assert.match(mean.ok ? "" : mean.message, /^Line 14: a mean must divide by its window length/)

  const unknown = parsePython(STARTER_SOURCE.replace("candle.close >", "candle.volume >"))
  assert.match(unknown.ok ? "" : unknown.message, /^Line 14: expected a candle field/)

  const regrouped = parsePython(STARTER_SOURCE.replace(/long = (.+)$/m, "long = ($1)"))
  assert.equal(regrouped.ok ? null : regrouped.line, 14)
})
