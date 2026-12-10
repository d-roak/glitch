import { useEffect, useMemo, useRef, useState } from "react"
import {
  Background, Controls, Handle, Position, ReactFlow, addEdge, useEdgesState, useNodesState,
  type Connection, type Edge, type Node, type NodeProps, type ReactFlowInstance,
} from "@xyflow/react"
import "@xyflow/react/dist/style.css"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import {
  COMPARATORS, FIELDS, INDICATORS, MAX_BARS, compileGraph, dataProblem, label, output, slots,
  type BlockData, type BlockGraph, type BlockKind, type Slot,
} from "@/lib/strategy-blocks"

type FlowNode = Node<{ block: BlockData }, "block">

const PALETTE: { group: string; items: { name: string; data: BlockData }[] }[] = [
  { group: "Values", items: [
    { name: "Price", data: { kind: "price", field: "close", ago: 0 } },
    { name: "Indicator", data: { kind: "indicator", fn: "highest", field: "high", bars: 24 } },
    { name: "Number", data: { kind: "number", value: "0" } },
  ] },
  { group: "Logic", items: [
    { name: "Compare", data: { kind: "compare", op: ">" } },
    { name: "All", data: { kind: "all" } },
    { name: "Any", data: { kind: "any" } },
    { name: "Not", data: { kind: "not" } },
  ] },
  { group: "Signals", items: [
    { name: "Long", data: { kind: "signal", side: "long" } },
    { name: "Short", data: { kind: "signal", side: "short" } },
  ] },
]

const ACCENT: Record<BlockKind, string> = {
  price: "text-chart-4", indicator: "text-chart-3", number: "text-muted-foreground",
  compare: "text-chart-2", all: "text-chart-2", any: "text-chart-2", not: "text-chart-2", signal: "text-primary",
}

const INDICATOR_NAMES: Record<(typeof INDICATORS)[number], string> = {
  highest: "Highest", lowest: "Lowest", mean: "Mean", change: "% change",
}

function BlockView({ data, selected }: NodeProps<FlowNode>) {
  const block = data.block
  const inputs = slots(block)
  const problem = dataProblem(block)
  return <div className={`min-w-40 border bg-card text-xs ${selected ? "border-ring" : problem ? "border-destructive" : "border-border"}`}>
    <div className={`border-b px-2 py-1 font-medium tracking-wider uppercase ${ACCENT[block.kind]}`}>{block.kind}</div>
    <div className="px-2 py-1.5">{label(block)}</div>
    {inputs.map((slot, index) => <Handle key={slot.handle} id={slot.handle} type="target" position={Position.Left}
      title={`${slot.handle}: ${slot.accepts}${slot.many ? ", several" : ""}`}
      style={{ top: `${((index + 1) * 100) / (inputs.length + 1)}%` }} />)}
    {inputs.length > 1 && inputs.map((slot, index) => <span key={slot.handle} aria-hidden="true"
      className="absolute -left-4 -translate-y-1/2 text-[10px] text-muted-foreground"
      style={{ top: `${((index + 1) * 100) / (inputs.length + 1)}%` }}>{slot.handle}</span>)}
    {output(block) && <Handle type="source" position={Position.Right} title={output(block) ?? undefined} />}
  </div>
}

const nodeTypes = { block: BlockView }

function toFlow(graph: BlockGraph): { nodes: FlowNode[]; edges: Edge[] } {
  return {
    nodes: graph.nodes.map(({ id, position, data }) => ({ id, position, type: "block", data: { block: data } })),
    edges: graph.edges.map(({ id, source, target, targetHandle }) => ({ id, source, target, targetHandle })),
  }
}

const SLOTS: readonly Slot[] = ["a", "b", "input", "inputs", "trigger"]

function toGraph(name: string, nodes: FlowNode[], edges: Edge[]): BlockGraph {
  return {
    name,
    nodes: nodes.map(({ id, position, data }) => ({ id, position, data: data.block })),
    edges: edges.map(({ id, source, target, targetHandle }) => {
      const slot = SLOTS.find(item => item === targetHandle)
      // xyflow only creates edges on the handles BlockView renders, so an unknown handle is a bug, not user input.
      if (!slot) throw new Error(`Connection ${id} uses unknown input ${String(targetHandle)}; expected ${SLOTS.join(", ")}`)
      return { id, source, target, targetHandle: slot }
    }),
  }
}

export function BlockEditor({ graph, readOnly, onChange, onIssues }: {
  graph: BlockGraph; readOnly: boolean; onChange: (source: string) => void; onIssues: (issues: string[]) => void
}) {
  const initial = useMemo(() => toFlow(graph), [graph])
  const [nodes, setNodes, onNodesChange] = useNodesState<FlowNode>(initial.nodes)
  const [edges, setEdges, onEdgesChange] = useEdgesState<Edge>(initial.edges)
  const [selected, setSelected] = useState<string | null>(null)
  const next = useRef(Math.max(0, ...graph.nodes.map(node => Number(node.id.replace(/^n/, "")) || 0)) + 1)
  const report = useRef({ onChange, onIssues })
  const flow = useRef<ReactFlowInstance<FlowNode, Edge> | null>(null)
  useEffect(() => { report.current = { onChange, onIssues } }, [onChange, onIssues])

  const compiled = useMemo(() => compileGraph(toGraph(graph.name, nodes, edges)), [graph.name, nodes, edges])
  const issues = useMemo(() => compiled.ok ? [] : compiled.errors, [compiled])
  useEffect(() => {
    report.current.onIssues(issues)
    if (compiled.ok) report.current.onChange(compiled.source)
  }, [compiled, issues])
  useEffect(() => () => report.current.onIssues([]), [])

  const byId = new Map(nodes.map(node => [node.id, node]))
  function validConnection(connection: Connection | Edge) {
    const source = byId.get(connection.source), target = byId.get(connection.target)
    if (!source || !target || source.id === target.id) return false
    const slot = slots(target.data.block).find(({ handle }) => handle === connection.targetHandle)
    return Boolean(slot && output(source.data.block) === slot.accepts)
  }
  function connect(connection: Connection) {
    const target = byId.get(connection.target)
    const slot = target && slots(target.data.block).find(({ handle }) => handle === connection.targetHandle)
    if (!slot) return
    setEdges(current => addEdge({ ...connection, id: `e-${connection.source}-${connection.target}-${slot.handle}` },
      // A single-input slot keeps only its newest connection.
      slot.many ? current : current.filter(edge => !(edge.target === connection.target && edge.targetHandle === slot.handle))))
  }
  function add(data: BlockData) {
    const id = `n${next.current++}`
    const column = data.kind === "signal" ? 3 : data.kind === "price" || data.kind === "indicator" || data.kind === "number" ? 0 : 1.5
    // Below the lowest block, so a new block never covers one that is already there.
    setNodes(current => [...current.map(node => ({ ...node, selected: false })), {
      id, type: "block", data: { block: data }, selected: true,
      position: { x: column * 260, y: current.length ? Math.max(...current.map(node => node.position.y)) + 120 : 0 },
    }])
    setSelected(id)
    requestAnimationFrame(() => void flow.current?.fitView({ padding: 0.15 }))
  }
  function remove(id: string) {
    setNodes(current => current.filter(node => node.id !== id))
    setEdges(current => current.filter(edge => edge.source !== id && edge.target !== id))
    setSelected(null)
  }
  function update(block: BlockData) {
    setNodes(current => current.map(node => node.id === selected ? { ...node, data: { block } } : node))
  }
  const active = selected ? byId.get(selected) : undefined

  return <div className="grid min-w-0 gap-3">
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2" role="group" aria-label="Add block">
      {PALETTE.map(({ group, items }) => <div key={group} className="flex flex-wrap items-center gap-1">
        <span className="mr-1 text-xs text-muted-foreground uppercase">{group}</span>
        {items.map(item => <Button key={item.name} type="button" size="sm" variant="outline"
          disabled={readOnly} onClick={() => add(item.data)}>{item.name}</Button>)}
      </div>)}
    </div>
    <div className="grid min-w-0 gap-3">
      <div className="h-[30rem] min-w-0 border" aria-label="Block canvas">
        <ReactFlow<FlowNode, Edge> nodes={nodes} edges={edges} nodeTypes={nodeTypes} colorMode="dark" fitView fitViewOptions={{ padding: 0.15 }}
          onInit={instance => { flow.current = instance }}
          onNodesChange={onNodesChange} onEdgesChange={onEdgesChange} onConnect={connect} isValidConnection={validConnection}
          onSelectionChange={({ nodes: picked }) => setSelected(picked[0]?.id ?? null)}
          nodesDraggable={!readOnly} nodesConnectable={!readOnly} edgesReconnectable={false}
          deleteKeyCode={readOnly ? null : ["Backspace", "Delete"]}>
          <Background gap={40} />
          <Controls position="top-right" showInteractive={false} />
        </ReactFlow>
      </div>
      <Inspector node={active} readOnly={readOnly} update={update}
        remove={() => { if (active) remove(active.id) }} />
    </div>
    {issues.length > 0
      ? <div role="status" className="grid gap-1 border border-destructive/60 px-3 py-2 text-sm">
        <span className="font-medium text-destructive">Python not updated: {issues.length} block {issues.length === 1 ? "problem" : "problems"}</span>
        <ul className="list-disc pl-5 text-muted-foreground">{issues.map(issue => <li key={issue}>{issue}</li>)}</ul>
      </div>
      : <p role="status" className="text-sm text-muted-foreground">Python matches the blocks. Long and short both true means flat.</p>}
  </div>
}

function Choice<T extends string>({ id, label, value, options, names, disabled, onChange }: {
  id: string; label: string; value: T; options: readonly T[]; names?: Record<T, string>; disabled: boolean; onChange: (value: T) => void
}) {
  return <div className="grid w-40 gap-1 text-sm">
    <label htmlFor={id}>{label}</label>
    <Select value={value} disabled={disabled} onValueChange={picked => {
      const found = options.find(option => option === picked)
      if (found) onChange(found)
    }}>
      <SelectTrigger id={id} className="w-full"><SelectValue /></SelectTrigger>
      <SelectContent>{options.map(option => <SelectItem key={option} value={option}>{names?.[option] ?? option}</SelectItem>)}</SelectContent>
    </Select>
  </div>
}

function Count({ id, label, value, min, disabled, onChange }: {
  id: string; label: string; value: number; min: number; disabled: boolean; onChange: (value: number) => void
}) {
  return <label htmlFor={id} className="grid w-28 gap-1 text-sm">{label}
    <Input id={id} type="number" min={min} max={MAX_BARS} step={1} value={Number.isNaN(value) ? "" : value} disabled={disabled}
      onChange={event => onChange(event.target.value === "" ? NaN : Number(event.target.value))} />
  </label>
}

function Inspector({ node, readOnly, update, remove }: {
  node: FlowNode | undefined; readOnly: boolean; update: (block: BlockData) => void; remove: () => void
}) {
  if (!node) return <p className="text-sm text-muted-foreground">Select a block to edit it. Drag from a right handle to a left handle to connect.</p>
  const block = node.data.block
  const problem = dataProblem(block)
  const id = `block-${node.id}`
  return <div className="flex flex-wrap items-end gap-3" aria-label="Selected block">
    <span className={`w-full text-xs font-medium uppercase ${ACCENT[block.kind]}`}>{block.kind} · {node.id}</span>
    {block.kind === "price" && <>
      <Choice id={`${id}-field`} label="Field" value={block.field} options={FIELDS} disabled={readOnly} onChange={field => update({ ...block, field })} />
      <Count id={`${id}-ago`} label="Bars ago" value={block.ago} min={0} disabled={readOnly} onChange={ago => update({ ...block, ago })} />
    </>}
    {block.kind === "indicator" && <>
      <Choice id={`${id}-fn`} label="Indicator" value={block.fn} options={INDICATORS} names={INDICATOR_NAMES} disabled={readOnly} onChange={fn => update({ ...block, fn })} />
      <Choice id={`${id}-field`} label="Field" value={block.field} options={FIELDS} disabled={readOnly} onChange={field => update({ ...block, field })} />
      <Count id={`${id}-bars`} label="Bars" value={block.bars} min={1} disabled={readOnly} onChange={bars => update({ ...block, bars })} />
    </>}
    {block.kind === "number" && <label htmlFor={`${id}-value`} className="grid w-40 gap-1 text-sm">Value
      <Input id={`${id}-value`} value={block.value} inputMode="decimal" disabled={readOnly} onChange={event => update({ ...block, value: event.target.value.trim() })} />
    </label>}
    {block.kind === "compare" && <Choice id={`${id}-op`} label="Comparison" value={block.op} options={COMPARATORS} disabled={readOnly} onChange={op => update({ ...block, op })} />}
    {block.kind === "signal" && <p className="text-sm text-muted-foreground">Targets {block.side} while its trigger is true.</p>}
    {(block.kind === "all" || block.kind === "any") && <p className="text-sm text-muted-foreground">Connect two or more conditions.</p>}
    {problem && <p className="text-sm text-destructive">{problem}</p>}
    {!readOnly && <Button type="button" size="sm" variant="outline" className="justify-self-start" onClick={remove}>Delete block</Button>}
  </div>
}
