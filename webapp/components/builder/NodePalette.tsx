"use client";

import { PlusIcon } from "@phosphor-icons/react";

import { PALETTE, type PaletteEntry } from "@/lib/strategy-graph";

export function NodePalette({ onAdd }: { onAdd: (entry: PaletteEntry) => void }) {
  return (
    <aside
      className="w-56 shrink-0 overflow-y-auto border-r"
      style={{ background: "var(--color-surface)", borderColor: "var(--color-border)" }}
    >
      <div className="px-4 py-3 text-xs uppercase tracking-wider" style={{ color: "var(--color-muted)" }}>
        Nodes
      </div>
      {PALETTE.map((section) => (
        <div key={section.group} className="px-2 pb-3">
          <div
            className="px-2 py-1 text-[10px] uppercase tracking-wider"
            style={{ color: "var(--color-muted)" }}
          >
            {section.group}
          </div>
          <ul className="space-y-0.5">
            {section.entries.map((entry, i) => (
              <li key={`${section.group}-${i}`}>
                <button
                  type="button"
                  onClick={() => onAdd(entry)}
                  className="w-full flex items-center gap-2 px-2 py-1.5 rounded-md text-sm text-left hover:bg-white/5"
                  style={{ color: "var(--color-text)" }}
                >
                  <PlusIcon size={12} style={{ color: "var(--color-muted)" }} />
                  <span>{entry.label}</span>
                </button>
              </li>
            ))}
          </ul>
        </div>
      ))}
    </aside>
  );
}
