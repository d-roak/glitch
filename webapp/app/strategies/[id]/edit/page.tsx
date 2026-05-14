"use client";

import "@xyflow/react/dist/style.css";

import { useCallback, useMemo, useState } from "react";
import {
  Background,
  Controls,
  MiniMap,
  ReactFlow,
  ReactFlowProvider,
  addEdge,
  useEdgesState,
  useNodesState,
  type Connection,
  type Edge,
  type Node,
} from "@xyflow/react";

import { BlockNode } from "@/components/builder/nodes/BlockNode";
import { NodePalette } from "@/components/builder/NodePalette";
import { Inspector } from "@/components/builder/Inspector";
import { JsonPreview } from "@/components/builder/JsonPreview";
import { TopBar, type SaveState } from "@/components/builder/TopBar";
import {
  emptyState,
  newId,
  toStrategyGraph,
  type AnyNodeData,
  type BuilderState,
  type PaletteEntry,
  type RiskEnvelope,
  type Schedule,
} from "@/lib/strategy-graph";

const NODE_TYPES = { block: BlockNode };

type BlockNodeShape = Node<{ payload: AnyNodeData }>;

export default function EditStrategy() {
  return (
    <ReactFlowProvider>
      <Editor />
    </ReactFlowProvider>
  );
}

function Editor() {
  const seed = useMemo(() => emptyState(), []);
  const [name, setName] = useState(seed.name);
  const [schedule, setSchedule] = useState<Schedule>(seed.schedule);
  const [risk, setRisk] = useState<RiskEnvelope>(seed.risk);
  const [nodes, setNodes, onNodesChange] = useNodesState<BlockNodeShape>([]);
  const [edges, setEdges, onEdgesChange] = useEdgesState<Edge>([]);
  const [tab, setTab] = useState<"inspector" | "json">("inspector");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [saveState, setSaveState] = useState<SaveState>({ status: "idle" });

  const onConnect = useCallback(
    (connection: Connection) => setEdges((eds) => addEdge(connection, eds)),
    [setEdges]
  );

  const onAdd = useCallback(
    (entry: PaletteEntry) => {
      setNodes((prev) => {
        const offset = prev.length;
        const node: BlockNodeShape = {
          id: newId(entry.kind),
          type: "block",
          position: {
            x: 160 + ((offset * 60) % 360),
            y: 100 + ((offset * 40) % 240),
          },
          data: { payload: entry.defaultData },
        };
        return [...prev, node];
      });
    },
    [setNodes]
  );

  const onChangeNodeData = useCallback(
    (id: string, data: AnyNodeData) => {
      setNodes((prev) =>
        prev.map((n) => (n.id === id ? { ...n, data: { payload: data } } : n))
      );
    },
    [setNodes]
  );

  const onDeleteNode = useCallback(
    (id: string) => {
      setNodes((prev) => prev.filter((n) => n.id !== id));
      setEdges((prev) => prev.filter((e) => e.source !== id && e.target !== id));
      if (selectedId === id) setSelectedId(null);
    },
    [setNodes, setEdges, selectedId]
  );

  const builderState: BuilderState = useMemo(
    () => ({
      name,
      schedule,
      risk,
      nodes: nodes.map((n) => ({
        id: n.id,
        position: n.position,
        data: n.data.payload,
      })),
      edges: edges.map((e) => ({
        id: e.id,
        source: e.source,
        target: e.target,
        targetHandle: (e.targetHandle as string) ?? "input",
      })),
    }),
    [name, schedule, risk, nodes, edges]
  );

  const graph = useMemo(() => toStrategyGraph(builderState), [builderState]);

  const onSave = useCallback(async () => {
    setSaveState({ status: "saving" });
    try {
      const res = await fetch("/api/glitch/v1/strategies", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ name, description: "", graph }),
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      setSaveState({ status: "saved" });
      setTimeout(() => setSaveState({ status: "idle" }), 2000);
    } catch (err) {
      setSaveState({ status: "error", message: err instanceof Error ? err.message : "unknown" });
    }
  }, [graph, name]);

  const onPatchState = useCallback((patch: Partial<BuilderState>) => {
    if (patch.name !== undefined) setName(patch.name);
    if (patch.schedule !== undefined) setSchedule(patch.schedule);
    if (patch.risk !== undefined) setRisk(patch.risk);
  }, []);

  const selected = nodes.find((n) => n.id === selectedId);
  const selectedBuilderNode = selected
    ? { id: selected.id, position: selected.position, data: selected.data.payload }
    : null;

  return (
    <div className="flex flex-col h-screen" style={{ background: "var(--color-bg)" }}>
      <TopBar
        state={{ name, schedule, risk, nodes: [], edges: [] }}
        onChange={onPatchState}
        onSave={onSave}
        saveState={saveState}
      />

      <div className="flex-1 flex overflow-hidden">
        <NodePalette onAdd={onAdd} />

        <div className="flex-1 relative" style={{ background: "var(--color-bg)" }}>
          <ReactFlow
            nodes={nodes}
            edges={edges}
            nodeTypes={NODE_TYPES}
            onNodesChange={onNodesChange}
            onEdgesChange={onEdgesChange}
            onConnect={onConnect}
            onNodeClick={(_, n) => setSelectedId(n.id)}
            onPaneClick={() => setSelectedId(null)}
            defaultViewport={{ x: 0, y: 0, zoom: 1 }}
            proOptions={{ hideAttribution: true }}
          >
            <Background color="#232838" gap={20} />
            <Controls showInteractive={false} />
            <MiniMap pannable zoomable maskColor="rgba(11, 13, 18, 0.7)" />
          </ReactFlow>
        </div>

        <aside
          className="w-80 shrink-0 border-l flex flex-col"
          style={{ background: "var(--color-surface)", borderColor: "var(--color-border)" }}
        >
          <div className="flex border-b" style={{ borderColor: "var(--color-border)" }}>
            <TabButton active={tab === "inspector"} onClick={() => setTab("inspector")}>
              Inspector
            </TabButton>
            <TabButton active={tab === "json"} onClick={() => setTab("json")}>
              JSON
            </TabButton>
          </div>
          {tab === "inspector" ? (
            <div className="flex-1 overflow-y-auto">
              <Inspector
                node={selectedBuilderNode}
                onChange={onChangeNodeData}
                onDelete={onDeleteNode}
              />
            </div>
          ) : (
            <JsonPreview graph={graph} />
          )}
        </aside>
      </div>
    </div>
  );
}

function TabButton({
  active,
  onClick,
  children,
}: {
  active: boolean;
  onClick: () => void;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="flex-1 py-2 text-xs uppercase tracking-wider"
      style={{
        color: active ? "var(--color-text)" : "var(--color-muted)",
        borderBottom: active ? "2px solid var(--color-accent)" : "2px solid transparent",
      }}
    >
      {children}
    </button>
  );
}
