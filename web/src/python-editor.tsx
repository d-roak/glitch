import { useEffect, useRef, useState } from "react"
import { Compartment, EditorState } from "@codemirror/state"
import { EditorView, highlightActiveLine, highlightSpecialChars, keymap, lineNumbers } from "@codemirror/view"
import { history, historyKeymap, defaultKeymap } from "@codemirror/commands"
import { bracketMatching, foldGutter, foldKeymap, indentOnInput, indentUnit } from "@codemirror/language"
import { python } from "@codemirror/lang-python"
import { oneDark } from "@codemirror/theme-one-dark"
import { autocompletion, closeBrackets, closeBracketsKeymap } from "@codemirror/autocomplete"
import { diagnosticCount, lintGutter, linter, lintKeymap, openLintPanel } from "@codemirror/lint"
import { highlightSelectionMatches, openSearchPanel, searchKeymap } from "@codemirror/search"
import { Button } from "@/components/ui/button"
import { saveStrategyKey } from "./strategy-keymap"
import { strategyCompletions, syntaxDiagnostics } from "./strategy-language"

export function PythonEditor({ source, onChange, readOnly, status, onSave }: { source: string; onChange: (source: string) => void; readOnly: boolean; status: string; onSave?: () => void }) {
  const host = useRef<HTMLDivElement>(null)
  const editor = useRef<EditorView | null>(null)
  const [position, setPosition] = useState("Ln 1, Col 1")
  const [problems, setProblems] = useState(0)
  const change = useRef(onChange)
  const save = useRef(onSave)
  const [access] = useState(() => new Compartment())
  useEffect(() => { change.current = onChange; save.current = onSave }, [onChange, onSave])
  const initial = useRef(source)

  useEffect(() => {
    if (!host.current) return
    const view = new EditorView({
      parent: host.current,
      doc: initial.current,
      extensions: [
        access.of([]),
        lineNumbers(), oneDark, python(), indentOnInput(), history(),
        indentUnit.of("    "), EditorState.tabSize.of(4),
        EditorState.allowMultipleSelections.of(true),
        highlightActiveLine(), highlightSelectionMatches(), highlightSpecialChars(),
        bracketMatching(), closeBrackets(), autocompletion({ override: strategyCompletions }), foldGutter(),
        linter(view => syntaxDiagnostics(view.state)), lintGutter(),
        keymap.of([...closeBracketsKeymap, ...searchKeymap, ...lintKeymap, ...foldKeymap, ...defaultKeymap, ...historyKeymap, saveStrategyKey(() => save.current)]),
        EditorView.contentAttributes.of({ "aria-label": "Python source", spellcheck: "false" }),
        EditorView.theme({ "&": { minHeight: "18rem", fontSize: "0.875rem" }, ".cm-scroller": { maxHeight: "30rem", overflow: "auto" }, ".cm-search input[type=text]": { maxWidth: "100%" } }),
        EditorView.updateListener.of(update => {
          if (update.docChanged) change.current(update.state.doc.toString())
          if (update.docChanged || update.selectionSet) {
            const head = update.state.selection.main.head
            const line = update.state.doc.lineAt(head)
            setPosition(`Ln ${line.number}, Col ${head - line.from + 1}`)
          }
          setProblems(diagnosticCount(update.state))
        }),
      ],
    })
    editor.current = view
    return () => { view.destroy(); editor.current = null }
  }, [access])

  useEffect(() => {
    editor.current?.dispatch({ effects: access.reconfigure([EditorState.readOnly.of(readOnly), EditorView.editable.of(!readOnly)]) })
  }, [access, readOnly])

  useEffect(() => {
    const view = editor.current
    if (view && view.state.doc.toString() !== source) {
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: source } })
    }
  }, [source])

  return <div className="min-w-0 overflow-hidden rounded-md border">
    <div className="flex flex-wrap gap-1 border-b bg-muted/40 p-1">
      <Button type="button" size="sm" variant="ghost" onClick={() => { if (editor.current) openSearchPanel(editor.current) }}>
        {readOnly ? "Find" : "Find / Replace"}
      </Button>
      <Button type="button" size="sm" variant="ghost" onClick={() => { if (editor.current) openLintPanel(editor.current) }}>
        Problems ({problems})
      </Button>
    </div>
    <div ref={host} />
    <div className="flex flex-wrap justify-between gap-x-3 border-t bg-muted/40 px-2 py-1 text-xs text-muted-foreground">
      <span>{status}</span>
      <span>{position}</span>
    </div>
  </div>
}
