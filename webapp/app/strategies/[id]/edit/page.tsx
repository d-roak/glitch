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
  applyEdgeChanges,
  applyNodeChanges,
  type Connection,
  type Edge,
  type EdgeChange,
  type Node,
  type NodeChange,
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
  type BuilderEdge,
  type BuilderNode,
  type BuilderState,
  type PaletteEntry,
} from "@/lib/strategy-graph";

const NODE_TYPES = { block: BlockNode };

export default function EditStrategy() {
  return (
    <ReactFlowProvider>
      <Editor />
    </ReactFlowProvider>
  );
}

function Editor() {
  const [state, setState] = useState<BuilderState>(() => emptyState());
  const [tab, setTab] = useState<"inspector" | "json">("inspector");
  const [selected, setSelected] = useState<string | null>(null);
  const [saveState, setSaveState] = useState<SaveState>({ status: "idle" });

  const flowNodes: Node[] = useMemo(
    () =>
      state.nodes.map((n) => ({
        id: n.id,
        type: "block",
        position: n.position,
        data: n.data,
        selected: n.id === selected,
      })),
    [state.nodes, selected]
  );

  const flowEdges: Edge[] = useMemo(
    () =>
      state.edges.map((e) => ({
        id: e.id,
        source: e.source,
        sourceHandle: "out",
        target: e.target,
        targetHandle: e.targetHandle,
      })),
    [state.edges]
  );

  const onNodesChange = useCallback((changes: NodeChange[]) => {
    setState((prev) => {
      const next = applyNodeChanges(changes, prev.nodes as unknown as Node[]);
      return {
        ...prev,
        nodes: next.map((n) => ({
          id: n.id,
          position: n.position,
          data: n.data as unknown as AnyNodeData,
        })),
      };
    });
    for (const ch of changes) {
      if (ch.type === "select" && ch.selected) setSelected(ch.id);
    }
  }, []);

  const onEdgesChange = useCallback((changes: EdgeChange[]) => {
    setState((prev) => {
      const next = applyEdgeChanges(changes, prev.edges as unknown as Edge[]);
      return {
        ...prev,
        edges: next.map((e) => ({
          id: e.id,
          source: e.source,
          target: e.target,
          targetHandle: (e.targetHandle as string) ?? "input",
        })),
      };
    });
  }, []);

  const onConnect = useCallback((connection: Connection) => {
    setState((prev) => {
      const next = addEdge(connection, prev.edges as unknown as Edge[]);
      return {
        ...prev,
        edges: next.map((e) => ({
          id: e.id,
          source: e.source,
          target: e.target,
          targetHandle: (e.targetHandle as string) ?? "input",
        })),
      };
    });
  }, []);

  const onAdd = useCallback((entry: PaletteEntry) => {
    setState((prev) => {
      const node: BuilderNode = {
        id: newId(entry.kind),
        position: { x: 120 + (prev.nodes.length * 40) % 400, y: 80 + ((prev.nodes.length * 60) % 320) },
        data: entry.defaultData,
      };
      return { ...prev, nodes: [...prev.nodes, node] };
    });
  }, []);

  const onChangeNodeData = useCallback((id: string, data: AnyNodeData) => {
    setState((prev) => ({
      ...prev,
      nodes: prev.nodes.map((n) => (n.id === id ? { ...n, data } : n)),
    }));
  }, []);

  const onDeleteNode = useCallback(
    (id: string) => {
      setState((prev) => ({
        ...prev,
        nodes: prev.nodes.filter((n) => n.id !== id),
        edges: prev.edges.filter((e) => e.source !== id && e.target !== id),
      }));
      if (selected === id) setSelected(null);
    },
    [selected]
  );

  const onPatchState = useCallback((patch: Partial<BuilderState>) => {
    setState((prev) => ({ ...prev, ...patch }));
  }, []);

  const graph = useMemo(() => toStrategyGraph(state), [state]);

  const onSave = useCallback(async () => {
    setSaveState({ status: "saving" });
    try {
      const res = await fetch("/api/glitch/v1/strategies", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ name: state.name, description: "", graph }),
      });
      if (!res.ok) throw new Error(`HTTP ${res.status}`);
      setSaveState({ status: "saved" });
      setTimeout(() => setSaveState({ status: "idle" }), 2000);
    } catch (err) {
      setSaveState({ status: "error", message: err instanceof Error ? err.message : "unknown" });
    }
  }, [graph, state.name]);

  const selectedNode = state.nodes.find((n) => n.id === selected) ?? null;

  return (
    <div className="min-h-screen flex flex-col h-screen" style={{ background: "var(--color-bg)" }}>
      <TopBar state={state} onChange={onPatchState} onSave={onSave} saveState={saveState} />

      <div className="flex-1 flex overflow-hidden">
        <NodePalette onAdd={onAdd} />

        <div className="flex-1 relative" style={{ background: "var(--color-bg)" }}>
          <ReactFlow
            nodes={flowNodes}
            edges={flowEdges}
            nodeTypes={NODE_TYPES}
            onNodesChange={onNodesChange}
            onEdgesChange={onEdgesChange}
            onConnect={onConnect}
            onPaneClick={() => setSelected(null)}
            fitView
            proOptions={{ hideAttribution: true }}
          >
            <Background color="#232838" gap={20} />
            <Controls
              showInteractive={false}
              style={{ background: "var(--color-surface)", borderColor: "var(--color-border)" }}
            />
            <MiniMap
              pannable
              zoomable
              maskColor="rgba(11, 13, 18, 0.7)"
              style={{ background: "var(--color-surface)" }}
            />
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
              <Inspector node={selectedNode} onChange={onChangeNodeData} onDelete={onDeleteNode} />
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
