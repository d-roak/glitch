import { useEffect, useState, type FormEvent } from "react"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { createStrategiesClient, type HypothesisDraft, type RunNote } from "@/lib/strategies-api"

const api = createStrategiesClient()
const fields = [["hypothesis", "Hypothesis"], ["rationale", "Rationale"], ["failure_mode", "Failure mode"]] as const
const textarea = "min-h-20 w-full rounded-md border bg-background p-2 text-sm"
const message = (error: unknown) => error instanceof Error ? error.message : String(error)

function TextField({ name, label, initial }: { name: string; label: string; initial?: string }) {
  return <label className="grid gap-1 text-sm font-medium">{label}
    <textarea className={textarea} name={name} defaultValue={initial} maxLength={2048} required />
  </label>
}

export function HypothesisDrafts() {
  const [ideas, setIdeas] = useState<HypothesisDraft[] | null>(null)
  const [editing, setEditing] = useState<HypothesisDraft | "new" | null>(null)
  const [revision, setRevision] = useState(0)
  const [pending, setPending] = useState(false)
  const [loadError, setLoadError] = useState("")
  const [saveError, setSaveError] = useState("")
  const [notice, setNotice] = useState("")
  useEffect(() => {
    const controller = new AbortController()
    void api.ideas(controller.signal).then(result => {
      if (!controller.signal.aborted) {
        setIdeas(result)
        setLoadError("")
      }
    }, error => {
      if (!controller.signal.aborted) setLoadError(message(error))
    })
    return () => controller.abort()
  }, [revision])

  const draft = editing === "new" ? undefined : editing ?? undefined
  function edit(entry: typeof editing) {
    setEditing(entry)
    setSaveError("")
    setNotice("")
  }
  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const form = new FormData(event.currentTarget)
    setPending(true)
    setSaveError("")
    try {
      await api.saveIdea({
        hypothesis: String(form.get("hypothesis")),
        rationale: String(form.get("rationale")),
        failure_mode: String(form.get("failure_mode")),
      }, draft)
      setEditing(null)
      setNotice("Draft saved.")
      setRevision(value => value + 1)
    } catch (error) {
      setSaveError(message(error))
    } finally {
      setPending(false)
    }
  }

  return <Card>
    <CardHeader>
      <CardTitle>Hypothesis drafts</CardTitle>
      <CardDescription>Develop ideas here before recording them in the Lab journal.</CardDescription>
    </CardHeader>
    <CardContent className="grid gap-3">
      {loadError && <p role="alert">{loadError}</p>}
      {notice && <p role="status">{notice}</p>}
      {editing === null && <div className="flex flex-wrap gap-2">
        <Button type="button" onClick={() => edit("new")}>Add hypothesis</Button>
        <Button type="button" variant="outline" onClick={() => setRevision(value => value + 1)}>Refresh drafts</Button>
      </div>}
      {editing !== null && <form key={draft?.id ?? "new"} onSubmit={save} className="grid gap-3">
        <fieldset disabled={pending} className="grid gap-3">
          <legend className="mb-2 font-semibold">{draft ? "Edit hypothesis" : "New hypothesis"}</legend>
          {fields.map(([name, label]) => <TextField key={name} name={name} label={label} initial={draft?.[name]} />)}
          <div className="flex gap-2">
            <Button type="submit">Save draft</Button>
            <Button type="button" variant="outline" onClick={() => edit(null)}>Cancel</Button>
          </div>
        </fieldset>
        {saveError && <p role="alert">{saveError}</p>}
      </form>}
      {ideas?.length === 0 && <p className="text-sm text-muted-foreground">No hypothesis drafts yet.</p>}
      {ideas?.map(idea => <details className="rounded-md border p-3 text-sm" key={idea.id}>
        <summary className="cursor-pointer break-words font-medium">{idea.hypothesis}</summary>
        <div className="mt-3 grid gap-2 whitespace-pre-wrap break-words">
          <p><strong>Rationale</strong> {idea.rationale}</p>
          <p><strong>Failure mode</strong> {idea.failure_mode}</p>
          <Button type="button" variant="outline" className="justify-self-start" disabled={editing !== null} onClick={() => edit(idea)}>Edit hypothesis</Button>
        </div>
      </details>)}
    </CardContent>
  </Card>
}

export function RunNotes({ id }: { id: string }) {
  const [notes, setNotes] = useState<RunNote[] | null>(null)
  const [revision, setRevision] = useState(0)
  const [pending, setPending] = useState(false)
  const [loadError, setLoadError] = useState("")
  const [saveError, setSaveError] = useState("")
  useEffect(() => {
    const controller = new AbortController()
    void api.notes(id, controller.signal).then(result => {
      if (!controller.signal.aborted) {
        setNotes(result)
        setLoadError("")
      }
    }, error => {
      if (!controller.signal.aborted) setLoadError(message(error))
    })
    return () => controller.abort()
  }, [id, revision])

  async function add(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const form = event.currentTarget
    const body = String(new FormData(form).get("body"))
    setPending(true)
    setSaveError("")
    try {
      await api.addNote(id, body)
      form.reset()
      setRevision(value => value + 1)
    } catch (error) {
      setSaveError(message(error))
    } finally {
      setPending(false)
    }
  }

  return <Card>
    <CardHeader>
      <CardTitle>Run notes</CardTitle>
      <CardDescription>Add a new note to correct or clarify an earlier one.</CardDescription>
    </CardHeader>
    <CardContent className="grid gap-3">
      <form onSubmit={add}>
        <fieldset disabled={pending} className="grid gap-2">
          <TextField name="body" label="New note" />
          <Button type="submit" className="justify-self-start">Add note</Button>
        </fieldset>
      </form>
      {saveError && <p role="alert">{saveError}</p>}
      {loadError && <div className="grid gap-2">
        <p role="alert">{loadError}</p>
        <Button type="button" variant="outline" className="justify-self-start" onClick={() => setRevision(value => value + 1)}>Retry loading notes</Button>
      </div>}
      {notes?.length === 0 && <p className="text-sm text-muted-foreground">No notes yet.</p>}
      {notes && notes.length > 0 && <ul className="grid gap-2">
        {notes.map(note => <li key={note.id} className="rounded-md border p-3 text-sm">
          <p className="text-muted-foreground">{new Date(note.created_at * 1000).toLocaleString()}</p>
          <p className="whitespace-pre-wrap break-words">{note.body}</p>
        </li>)}
      </ul>}
    </CardContent>
  </Card>
}
