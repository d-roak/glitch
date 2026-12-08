import { useEffect, useRef, useState } from "react"
import { Annotation, Compartment, EditorState } from "@codemirror/state"
import { EditorView, highlightActiveLine, highlightSpecialChars, keymap, lineNumbers } from "@codemirror/view"
import { history, historyKeymap, defaultKeymap } from "@codemirror/commands"
import { bracketMatching, foldGutter, foldKeymap, indentOnInput, indentUnit } from "@codemirror/language"
import { python } from "@codemirror/lang-python"
import { oneDark } from "@codemirror/theme-one-dark"
import { autocompletion, closeBrackets, closeBracketsKeymap, startCompletion } from "@codemirror/autocomplete"
import { diagnosticCount, lintGutter, linter, lintKeymap, openLintPanel } from "@codemirror/lint"
import { highlightSelectionMatches, openSearchPanel, searchKeymap } from "@codemirror/search"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { saveStrategyKey, strategyActionKey } from "./strategy-keymap"
import { strategyCompletions, syntaxDiagnostics } from "./strategy-language"

const externalSource = Annotation.define<boolean>()

export function PythonEditor({ source, onChange, readOnly, status, onSave, onBacktest }: { source: string; onChange: (source: string) => void; readOnly: boolean; status: string; onSave?: () => void; onBacktest?: () => void }) {
  const host = useRef<HTMLDivElement>(null)
  const editor = useRef<EditorView | null>(null)
  const [position, setPosition] = useState("Ln 1, Col 1")
  const [problems, setProblems] = useState(0)
  const [palette, setPalette] = useState(false)
  const [query, setQuery] = useState("")
  const afterPalette = useRef<(() => void) | null>(null)
  function openPalette() {
    setQuery("")
    setPalette(true)
  }
  const backtest = useRef(onBacktest)
  const change = useRef(onChange)
  const save = useRef(onSave)
  const [access] = useState(() => new Compartment())
  useEffect(() => { change.current = onChange; save.current = onSave; backtest.current = onBacktest }, [onChange, onSave, onBacktest])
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
        keymap.of([
          saveStrategyKey(() => save.current), strategyActionKey("Mod-Shift-p", () => openPalette),
          strategyActionKey("Mod-Enter", () => backtest.current),
          ...closeBracketsKeymap, ...searchKeymap, ...lintKeymap, ...foldKeymap, ...defaultKeymap, ...historyKeymap,
        ]),
        EditorView.contentAttributes.of({ "aria-label": "Python source", spellcheck: "false" }),
        EditorView.theme({ "&": { minHeight: "18rem", fontSize: "0.875rem" }, ".cm-scroller": { maxHeight: "30rem", overflow: "auto" }, ".cm-search input[type=text]": { maxWidth: "100%" } }),
        EditorView.updateListener.of(update => {
          if (update.docChanged && update.transactions.some(transaction => !transaction.annotation(externalSource))) change.current(update.state.doc.toString())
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
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: source }, annotations: externalSource.of(true) })
    }
  }, [source])

  const commands: { label: string; shortcut?: string; run?: (view: EditorView) => void }[] = [
    { label: "Save as new version", shortcut: "Ctrl/⌘ S", run: !readOnly ? onSave : undefined },
    { label: "Configure backtest", shortcut: "Ctrl/⌘ Enter", run: onBacktest },
    { label: readOnly ? "Find" : "Find / Replace", run: openSearchPanel },
    { label: "Show Problems", run: openLintPanel },
    { label: "Show completions", run: !readOnly ? startCompletion : undefined },
  ]
  const matchingCommands = commands.filter(command => command.run && command.label.toLowerCase().includes(query.trim().toLowerCase()))

  return <div className="min-w-0 overflow-hidden rounded-md border">
    <div className="flex flex-wrap gap-1 border-b bg-muted/40 p-1">
      <Button type="button" size="sm" variant="ghost" onClick={() => { if (editor.current) openSearchPanel(editor.current) }}>
        {readOnly ? "Find" : "Find / Replace"}
      </Button>
      <Button type="button" size="sm" variant="ghost" onClick={() => { if (editor.current) openLintPanel(editor.current) }}>
        Problems ({problems})
      </Button>
      <Button type="button" size="sm" variant="ghost" onClick={openPalette} title="Ctrl/⌘ Shift P">Commands</Button>
    </div>
    <Dialog open={palette} onOpenChange={setPalette}>
      <DialogContent onCloseAutoFocus={event => {
        event.preventDefault()
        editor.current?.focus()
        const run = afterPalette.current
        afterPalette.current = null
        run?.()
      }}>
        <DialogHeader><DialogTitle>Editor commands</DialogTitle>
          <DialogDescription>Filter commands by name.</DialogDescription>
        </DialogHeader>
        <Input aria-label="Filter editor commands" value={query} onChange={event => setQuery(event.target.value)} />
        <div className="grid gap-1">
          {matchingCommands.map(command => <Button key={command.label} type="button" variant="ghost"
            className="justify-between gap-2" onClick={() => {
              afterPalette.current = () => {
                if (editor.current) command.run?.(editor.current)
              }
              setPalette(false)
            }}>
            {command.label}{command.shortcut && <kbd className="text-xs text-muted-foreground">{command.shortcut}</kbd>}
          </Button>)}
          {!matchingCommands.length && <p className="text-sm text-muted-foreground">No matching commands.</p>}
        </div>
      </DialogContent>
    </Dialog>
    <div ref={host} />
    <div className="flex flex-wrap justify-between gap-x-3 border-t bg-muted/40 px-2 py-1 text-xs text-muted-foreground">
      <span>{status}</span>
      <span>{position}</span>
    </div>
  </div>
}
