"use client";

import { useEffect, useRef, useState } from "react";

type Mode = "blocks" | "code";

type Tone = "default" | "accent" | "cyan" | "magenta" | "amber" | "danger";

type ParamRow = { key: string; value: string; tone?: Tone };

type PreviewNode = {
	id: string;
	kind: "source" | "indicator" | "condition" | "action";
	fn: string;
	title: string;
	rows: ParamRow[];
	x: number;
	y: number;
	height: number;
};

const NODE_WIDTH = 200;

const NODES: PreviewNode[] = [
	{
		id: "p_btc",
		kind: "source",
		fn: "asset.price",
		title: "BTC Spot",
		rows: [
			{ key: "venue", value: "binance", tone: "cyan" },
			{ key: "field", value: "price", tone: "magenta" },
		],
		x: 16,
		y: 110,
		height: 116,
	},
	{
		id: "high1h",
		kind: "indicator",
		fn: "rolling_max",
		title: "1h_high",
		rows: [
			{ key: "input", value: "BTC.price", tone: "default" },
			{ key: "window", value: "1h", tone: "amber" },
		],
		x: 296,
		y: 16,
		height: 116,
	},
	{
		id: "drop",
		kind: "indicator",
		fn: "pct_change_from",
		title: "drawdown",
		rows: [
			{ key: "input", value: "BTC.price", tone: "default" },
			{ key: "ref", value: "1h_high", tone: "default" },
		],
		x: 296,
		y: 196,
		height: 116,
	},
	{
		id: "trig",
		kind: "condition",
		fn: "lt",
		title: ">10% drawdown",
		rows: [
			{ key: "input", value: "drawdown", tone: "default" },
			{ key: "value", value: "-0.10", tone: "danger" },
		],
		x: 576,
		y: 110,
		height: 116,
	},
	{
		id: "perp",
		kind: "action",
		fn: "open_position",
		title: "BTC Perp · LONG",
		rows: [
			{ key: "venue", value: "hyperliquid", tone: "cyan" },
			{ key: "asset", value: "BTC-PERP", tone: "default" },
			{ key: "side", value: "buy", tone: "accent" },
			{ key: "size", value: "5% portfolio", tone: "amber" },
			{ key: "leverage", value: "20×", tone: "magenta" },
		],
		x: 856,
		y: 16,
		height: 168,
	},
	{
		id: "no_5m",
		kind: "action",
		fn: "open_position",
		title: "BTC Up or Down 5m · NO",
		rows: [
			{ key: "venue", value: "polymarket", tone: "cyan" },
			{ key: "market", value: "btc-up-or-down-5m", tone: "default" },
			{ key: "outcome", value: "NO", tone: "danger" },
			{ key: "side", value: "buy", tone: "accent" },
			{ key: "size", value: "2% portfolio", tone: "amber" },
		],
		x: 856,
		y: 204,
		height: 168,
	},
];

type Side = "left" | "right" | "top" | "bottom";

type Edge = {
	from: string;
	to: string;
	slot: string;
	carries: "numeric" | "bool";
	sourceSide?: Side; // defaults to "right"
	targetSide?: Side; // defaults to "left"
};

const EDGES: Edge[] = [
	{ from: "p_btc", to: "high1h", slot: "input", carries: "numeric" },
	{ from: "p_btc", to: "drop", slot: "input", carries: "numeric" },
	{
		from: "high1h",
		to: "drop",
		slot: "ref",
		carries: "numeric",
		sourceSide: "bottom",
		targetSide: "top",
	},
	{ from: "drop", to: "trig", slot: "input", carries: "numeric" },
	{ from: "trig", to: "perp", slot: "trigger", carries: "bool" },
	{ from: "trig", to: "no_5m", slot: "trigger", carries: "bool" },
];

const KIND_COLORS: Record<
	PreviewNode["kind"],
	{ bg: string; fg: string; border: string }
> = {
	source: { bg: "#13141d", fg: "#9aa3b8", border: "rgba(154,163,184,0.25)" },
	indicator: {
		bg: "#0a1f24",
		fg: "var(--color-cyan)",
		border: "rgba(34,211,238,0.30)",
	},
	condition: { bg: "#2a2010", fg: "#fbbf24", border: "rgba(251,191,36,0.30)" },
	action: {
		bg: "#0a1f12",
		fg: "var(--color-accent)",
		border: "rgba(34,197,94,0.35)",
	},
};

const TONE_COLOR: Record<Tone, string> = {
	default: "var(--color-text)",
	accent: "var(--color-accent)",
	cyan: "var(--color-cyan)",
	magenta: "var(--color-magenta)",
	amber: "#fbbf24",
	danger: "var(--color-danger)",
};

const CANVAS_WIDTH = 1080;
const CANVAS_HEIGHT = 400;

export function StrategyPreview() {
	const [mode, setMode] = useState<Mode>("blocks");

	return (
		<div
			className="rounded-md border overflow-hidden"
			style={{
				background: "var(--color-surface)",
				borderColor: "var(--color-border)",
			}}
		>
			<div
				className="flex items-center justify-between px-4 py-2 border-b text-[10px] uppercase tracking-wider"
				style={{
					borderColor: "var(--color-border)",
					color: "var(--color-muted)",
				}}
			>
				<div className="flex items-center gap-2">
					<span
						className="w-2 h-2 rounded-full"
						style={{ background: "var(--color-danger)" }}
					/>
					<span
						className="w-2 h-2 rounded-full"
						style={{ background: "var(--color-magenta)" }}
					/>
					<span
						className="w-2 h-2 rounded-full"
						style={{ background: "var(--color-accent)" }}
					/>
					<span className="ml-2">btc-drawdown · hedged long</span>
				</div>
				<div className="flex items-center gap-1">
					<Tab active={mode === "blocks"} onClick={() => setMode("blocks")}>
						blocks
					</Tab>
					<Tab active={mode === "code"} onClick={() => setMode("code")}>
						code
					</Tab>
				</div>
			</div>

			{mode === "blocks" ? <BlocksCanvas /> : <CodeView />}
		</div>
	);
}

function Tab({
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
			className="px-3 py-1 rounded text-[10px] uppercase tracking-wider"
			style={{
				color: active ? "var(--color-text)" : "var(--color-muted)",
				background: active ? "var(--color-surface-2)" : "transparent",
				borderBottom: active
					? "1px solid var(--color-accent)"
					: "1px solid transparent",
			}}
		>
			{children}
		</button>
	);
}

function portOnSide(node: PreviewNode, side: Side): { x: number; y: number } {
	switch (side) {
		case "left":
			return { x: node.x, y: node.y + node.height / 2 };
		case "right":
			return { x: node.x + NODE_WIDTH, y: node.y + node.height / 2 };
		case "top":
			return { x: node.x + NODE_WIDTH / 2, y: node.y };
		case "bottom":
			return { x: node.x + NODE_WIDTH / 2, y: node.y + node.height };
	}
}

function bezier(
	x1: number,
	y1: number,
	sourceSide: Side,
	x2: number,
	y2: number,
	targetSide: Side,
): string {
	const horizontalEnd = (s: Side) => s === "left" || s === "right";
	const c1 = horizontalEnd(sourceSide)
		? { x: (x1 + x2) / 2, y: y1 }
		: { x: x1, y: (y1 + y2) / 2 };
	const c2 = horizontalEnd(targetSide)
		? { x: (x1 + x2) / 2, y: y2 }
		: { x: x2, y: (y1 + y2) / 2 };
	return `M${x1},${y1} C${c1.x},${c1.y} ${c2.x},${c2.y} ${x2},${y2}`;
}

function labelPosition(x: number, y: number, side: Side) {
	switch (side) {
		case "left":
			return { x: x - 6, y: y - 6, anchor: "end" as const };
		case "right":
			return { x: x + 6, y: y - 6, anchor: "start" as const };
		case "top":
			return { x: x + 8, y: y - 4, anchor: "start" as const };
		case "bottom":
			return { x: x + 8, y: y + 12, anchor: "start" as const };
	}
}

function BlocksCanvas() {
	const byId = new Map(NODES.map((n) => [n.id, n] as const));
	const [pan, setPan] = useState({ x: 0, y: 0 });
	const dragRef = useRef<{
		startX: number;
		startY: number;
		baseX: number;
		baseY: number;
	} | null>(null);
	const [dragging, setDragging] = useState(false);

	const onMouseDown = (e: React.MouseEvent<HTMLDivElement>) => {
		dragRef.current = {
			startX: e.clientX,
			startY: e.clientY,
			baseX: pan.x,
			baseY: pan.y,
		};
		setDragging(true);
	};

	const onTouchStart = (e: React.TouchEvent<HTMLDivElement>) => {
		if (e.touches.length !== 1) return;
		const touch = e.touches[0];
		dragRef.current = {
			startX: touch.clientX,
			startY: touch.clientY,
			baseX: pan.x,
			baseY: pan.y,
		};
		setDragging(true);
	};

	useEffect(() => {
		if (!dragging) return;
		const onMove = (e: MouseEvent) => {
			const d = dragRef.current;
			if (!d) return;
			setPan({
				x: d.baseX + (e.clientX - d.startX),
				y: d.baseY + (e.clientY - d.startY),
			});
		};
		const onTouchMove = (e: TouchEvent) => {
			if (e.touches.length !== 1) return;
			const touch = e.touches[0];
			const d = dragRef.current;
			if (!d) return;
			setPan({
				x: d.baseX + (touch.clientX - d.startX),
				y: d.baseY + (touch.clientY - d.startY),
			});
		};
		const onUp = () => {
			dragRef.current = null;
			setDragging(false);
		};
		window.addEventListener("mousemove", onMove);
		window.addEventListener("mouseup", onUp);
		window.addEventListener("touchmove", onTouchMove);
		window.addEventListener("touchend", onUp);
		return () => {
			window.removeEventListener("mousemove", onMove);
			window.removeEventListener("mouseup", onUp);
			window.removeEventListener("touchmove", onTouchMove);
			window.removeEventListener("touchend", onUp);
		};
	}, [dragging]);

	return (
		<div
			className="relative grid-bg overflow-hidden select-none"
			style={{
				height: CANVAS_HEIGHT,
				cursor: dragging ? "grabbing" : "grab",
				touchAction: "none",
			}}
			onMouseDown={onMouseDown}
			onTouchStart={onTouchStart}
		>
			<div
				style={{
					position: "relative",
					width: CANVAS_WIDTH,
					height: CANVAS_HEIGHT,
					transform: `translate3d(${pan.x}px, ${pan.y}px, 0)`,
					transition: dragging ? "none" : "transform 120ms ease-out",
					willChange: "transform",
				}}
			>
				<svg
					width={CANVAS_WIDTH}
					height={CANVAS_HEIGHT}
					className="absolute inset-0 pointer-events-none"
					style={{ overflow: "visible" }}
				>
					<defs>
						<marker
							id="arrow-numeric"
							viewBox="0 0 10 10"
							refX="8"
							refY="5"
							markerWidth="6"
							markerHeight="6"
							orient="auto-start-reverse"
						>
							<path d="M0,0 L10,5 L0,10 z" fill="var(--color-cyan)" />
						</marker>
						<marker
							id="arrow-bool"
							viewBox="0 0 10 10"
							refX="8"
							refY="5"
							markerWidth="6"
							markerHeight="6"
							orient="auto-start-reverse"
						>
							<path d="M0,0 L10,5 L0,10 z" fill="var(--color-accent)" />
						</marker>
					</defs>
					{EDGES.map((e) => {
						const a = byId.get(e.from)!;
						const b = byId.get(e.to)!;
						const sourceSide = e.sourceSide ?? "right";
						const targetSide = e.targetSide ?? "left";
						const src = portOnSide(a, sourceSide);
						const tgt = portOnSide(b, targetSide);
						const d = bezier(
							src.x,
							src.y,
							sourceSide,
							tgt.x,
							tgt.y,
							targetSide,
						);
						const color =
							e.carries === "numeric"
								? "var(--color-cyan)"
								: "var(--color-accent)";
						const marker =
							e.carries === "numeric"
								? "url(#arrow-numeric)"
								: "url(#arrow-bool)";
						const label = labelPosition(tgt.x, tgt.y, targetSide);
						return (
							<g key={`${e.from}->${e.to}-${e.slot}`}>
								<path
									d={d}
									stroke={color}
									strokeOpacity={0.55}
									strokeWidth={1.25}
									fill="none"
									markerEnd={marker}
								/>
								<text
									x={label.x}
									y={label.y}
									textAnchor={label.anchor}
									fontSize={9}
									fill={color}
									opacity={0.85}
									style={{ textTransform: "uppercase", letterSpacing: "0.1em" }}
								>
									{e.slot}
								</text>
							</g>
						);
					})}
				</svg>

				{NODES.map((node) => (
					<NodeCard key={node.id} node={node} />
				))}
			</div>
		</div>
	);
}

function NodeCard({ node }: { node: PreviewNode }) {
	const palette = KIND_COLORS[node.kind];
	return (
		<div
			className="absolute rounded-lg border text-[11px] font-mono"
			style={{
				left: node.x,
				top: node.y,
				width: NODE_WIDTH,
				height: node.height,
				background: "var(--color-surface)",
				borderColor: palette.border,
			}}
		>
			<div
				className="flex items-center justify-between px-3 py-1.5 rounded-t-lg text-[10px] uppercase tracking-wider"
				style={{ background: palette.bg, color: palette.fg }}
			>
				<span className="font-medium">{node.kind}</span>
				<span style={{ opacity: 0.75 }}>{node.fn}</span>
			</div>
			<div className="px-3 pt-2 pb-2">
				<div
					className="font-medium mb-1.5"
					style={{ color: "var(--color-text)" }}
				>
					{node.title}
				</div>
				<div className="space-y-0.5 mt-1">
					{node.rows.map((row) => (
						<div
							key={row.key}
							className="flex items-center justify-between gap-2"
						>
							<span style={{ color: "var(--color-muted)" }}>{row.key}</span>
							<span
								className="truncate"
								style={{ color: TONE_COLOR[row.tone ?? "default"] }}
							>
								{row.value}
							</span>
						</div>
					))}
				</div>
			</div>
		</div>
	);
}

function CodeView() {
	return (
		<pre
			className="font-mono text-[12px] leading-relaxed px-6 py-5 overflow-x-auto grid-bg"
			style={{ height: CANVAS_HEIGHT, color: "var(--color-text)" }}
		>
			<Ln>
				<K>from</K> <I>glitch_trading</I> <K>import</K>{" "}
				<I>Strategy, sources, indicators, actions</I>
			</Ln>
			<Ln> </Ln>
			<Ln>
				strat = <C>Strategy</C>(name=<S>&quot;btc-drawdown-hedged&quot;</S>)
			</Ln>
			<Ln>
				strat.<C>risk</C>(max_notional_pct=<N>0.07</N>, max_leverage=<N>20</N>,
				stop_loss_pct=<N>0.08</N>)
			</Ln>
			<Ln> </Ln>
			<Ln>
				price = sources.<C>price</C>(<S>&quot;BTC&quot;</S>)
			</Ln>
			<Ln>
				high1h = indicators.<C>rolling_max</C>(price, window=
				<S>&quot;1h&quot;</S>)
			</Ln>
			<Ln>
				drop = indicators.<C>pct_change_from</C>(price, ref=high1h)
			</Ln>
			<Ln> </Ln>
			<Ln>
				s.<C>when</C>(drop &lt; <N>-0.10</N>).<C>do</C>(
			</Ln>
			<Ln>
				{"    "}actions.<C>open_position</C>(venue=
				<S>&quot;hyperliquid&quot;</S>, asset=<S>&quot;BTC-PERP&quot;</S>,
			</Ln>
			<Ln>
				{"                      "}side=<S>&quot;buy&quot;</S>,
				size_pct_portfolio=<N>0.05</N>, leverage=<N>20</N>),
			</Ln>
			<Ln>
				{"    "}actions.<C>open_position</C>(venue=<S>&quot;polymarket&quot;</S>
				,
			</Ln>
			<Ln>
				{"                      "}market=<S>&quot;btc-up-or-down-5m&quot;</S>,
				outcome=<S>&quot;no&quot;</S>,
			</Ln>
			<Ln>
				{"                      "}side=<S>&quot;buy&quot;</S>,
				size_pct_portfolio=<N>0.02</N>),
			</Ln>
			<Ln>)</Ln>
		</pre>
	);
}

function Ln({ children }: { children: React.ReactNode }) {
	return <div className="whitespace-pre">{children}</div>;
}
function K({ children }: { children: React.ReactNode }) {
	return <span style={{ color: "var(--color-magenta)" }}>{children}</span>;
}
function C({ children }: { children: React.ReactNode }) {
	return <span style={{ color: "var(--color-cyan)" }}>{children}</span>;
}
function I({ children }: { children: React.ReactNode }) {
	return <span style={{ color: "var(--color-text)" }}>{children}</span>;
}
function S({ children }: { children: React.ReactNode }) {
	return <span style={{ color: "var(--color-accent)" }}>{children}</span>;
}
function N({ children }: { children: React.ReactNode }) {
	return <span style={{ color: "#fbbf24" }}>{children}</span>;
}
