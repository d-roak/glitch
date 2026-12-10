import { Input } from "@/components/ui/input"

const restFields = [
  ["path_template", "URL path template"], ["rows", "Rows pointer"], ["time", "Time pointer"],
  ["open", "Open pointer"], ["high", "High pointer"], ["low", "Low pointer"],
  ["close", "Close pointer"], ["volume", "Volume pointer"],
] as const

export function RestSettingsFields({ defaults, disabled }: { defaults: Record<string, string>; disabled: boolean }) {
  return <fieldset className="grid gap-2 rounded-md border p-3">
    <legend>REST response format</legend>
    <label className="grid gap-1">Pagination
      <select name="pagination" defaultValue={defaults.pagination} disabled={disabled} className="rounded-md border bg-background p-2">
        <option value="none">Single response</option>
        <option value="offset">Offset and limit</option>
      </select>
    </label>
    <p className="text-xs text-muted-foreground">
      Use {"{symbol}, {interval}, {start_ms}, and {end_ms}"} in the template. For offset pagination add {"{offset} and {limit}"}.
      Leave the rows pointer empty for a top-level array. Time values are Unix milliseconds.
    </p>
    <div className="grid grid-cols-2 gap-2">
      {restFields.map(([name, label]) => <label key={name}
        className={name === "path_template" ? "col-span-2 grid gap-1" : "grid gap-1"}>{label}
        <Input name={name} defaultValue={defaults[name]} required={name !== "rows"} disabled={disabled} spellCheck={false} />
      </label>)}
    </div>
  </fieldset>
}
