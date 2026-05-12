"use client";

import { CheckIcon, CopyIcon } from "@phosphor-icons/react";
import { useState } from "react";

export function JsonPreview({ graph }: { graph: Record<string, unknown> }) {
  const [copied, setCopied] = useState(false);
  const text = JSON.stringify(graph, null, 2);

  return (
    <div className="flex flex-col h-full">
      <div className="flex items-center justify-between px-4 py-2 border-b" style={{ borderColor: "var(--color-border)" }}>
        <span className="text-xs uppercase tracking-wider" style={{ color: "var(--color-muted)" }}>
          Strategy graph
        </span>
        <button
          type="button"
          onClick={async () => {
            await navigator.clipboard.writeText(text);
            setCopied(true);
            setTimeout(() => setCopied(false), 1500);
          }}
          className="inline-flex items-center gap-1 text-xs"
          style={{ color: "var(--color-muted)" }}
        >
          {copied ? <CheckIcon size={12} /> : <CopyIcon size={12} />}
          {copied ? "copied" : "copy"}
        </button>
      </div>
      <pre
        className="flex-1 overflow-auto text-[11px] leading-relaxed px-4 py-3 font-mono"
        style={{ color: "var(--color-text)" }}
      >
        {text}
      </pre>
    </div>
  );
}
