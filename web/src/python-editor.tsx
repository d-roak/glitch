import { useEffect, useRef, useState } from "react"
import { Compartment, EditorState } from "@codemirror/state"
import { EditorView, keymap, lineNumbers } from "@codemirror/view"
import { history, historyKeymap, defaultKeymap } from "@codemirror/commands"
import { indentOnInput } from "@codemirror/language"
import { python } from "@codemirror/lang-python"
import { oneDark } from "@codemirror/theme-one-dark"

export function PythonEditor({ source, onChange, readOnly }: { source: string; onChange: (source: string) => void; readOnly: boolean }) {
  const host = useRef<HTMLDivElement>(null)
  const editor = useRef<EditorView | null>(null)
  const change = useRef(onChange)
  const [access] = useState(() => new Compartment())
  useEffect(() => { change.current = onChange }, [onChange])
  const initial = useRef(source)

  useEffect(() => {
    if (!host.current) return
    const view = new EditorView({
      parent: host.current,
      doc: initial.current,
      extensions: [
        access.of(EditorState.readOnly.of(false)), lineNumbers(), oneDark, python(), indentOnInput(), history(),
        keymap.of([...defaultKeymap, ...historyKeymap]),
        EditorState.tabSize.of(4),
        EditorView.contentAttributes.of({ "aria-label": "Python source", spellcheck: "false" }),
        EditorView.theme({ "&": { minHeight: "18rem", fontSize: "0.875rem" }, ".cm-scroller": { maxHeight: "30rem", overflow: "auto" } }),
        EditorView.updateListener.of(update => {
          if (update.docChanged) change.current(update.state.doc.toString())
        }),
      ],
    })
    editor.current = view
    return () => { view.destroy(); editor.current = null }
  }, [access])

  useEffect(() => {
    editor.current?.dispatch({ effects: access.reconfigure(EditorState.readOnly.of(readOnly)) })
  }, [access, readOnly])

  useEffect(() => {
    const view = editor.current
    if (view && view.state.doc.toString() !== source) {
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: source } })
    }
  }, [source])

  return <div ref={host} className="min-w-0 overflow-hidden rounded-md border" />
}
